//! Reindenting on save (ADR 0216): before the whitespace cleanup and the final newline, a save
//! reindents the lines edited since the file was read or saved, or every line, as `[save]
//! indent` says, by the buffer's mode's rules, as `C-x h C-M-\` does.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads: it runs on the UI thread,
//! within `indent-region`'s budget, and lines past it keep their indentation.
//!
//! The rules read one pass from the buffer's start, as over a whole-buffer region, so that no
//! line is placed from an anchor that may sit inside a string; with `true` only the edited lines
//! of it change.

use std::ops::Range;

use super::leads::{Lead, is_right, leads_of, push_lead, read_cost};
use super::makefile::{keeps_recipe_tabs, recipe_columns};
use super::region::{MAX_CHANGED_LINES, REGION_INSERT, REGION_LIMIT};
use super::{Rules, reindenting};
use crate::buffer::{Buffer, BufferId, Mode, Replacement};
use crate::editor::trim::Reindented;
use crate::editor::{Editor, IndentOnSave};
use crate::indent::{Answer, Budget, LINE_LOOKBACK, Line, Settings};
use crate::rope::Rope;

/// What the lines of one save may cost to read, as [`read_cost`] counts it, leaving the rules'
/// budget room for a lookback.
const READ_LIMIT: usize = REGION_LIMIT - LINE_LOOKBACK;

impl Editor {
    /// Sets what a save reindents. It applies from the next save.
    pub fn set_indent_on_save(&mut self, on_save: IndentOnSave) {
        self.indent_on_save = on_save;
    }

    /// Reindents `id` for a save, as the setting says, in a mode with rules to reindent lines
    /// by and a buffer that may be edited: each line answered a column it does not have gets
    /// it, in one edit. A line the rules keep, as inside a string or a heredoc, stays; so does
    /// a blank line with a cursor on it, so the person can save and type on, and every line
    /// past the budget. Returns the undo state before and how many lines moved, if the text
    /// changed: a blank line emptied is none. It never refuses: the save goes on whatever it did.
    pub(in crate::editor) fn reindent_for_save(&mut self, id: BufferId) -> Option<Reindented> {
        self.settle_indent(id);
        let buffer = self.buffer(id)?;
        if buffer.read_only().is_some() {
            return None;
        }
        if is_laid_out_by_hand(buffer) {
            return None;
        }
        let recipes = keeps_recipe_tabs(buffer);
        let rules = reindenting(buffer);
        if rules.is_none() && !recipes {
            return None;
        }
        let rope = buffer.text();
        let edited = match self.indent_on_save {
            IndentOnSave::Off => return None,
            IndentOnSave::Edited => Some(buffer.edited_ranges()),
            IndentOnSave::All => None,
        };
        // From the start, to the last edited line, or to the end.
        let wanted = match &edited {
            Some(ranges) => rows_through(rope, ranges.last()?),
            None => row_count(rope),
        };
        let end = rows_within(rope, wanted, READ_LIMIT);
        if end == 0 {
            return None;
        }
        let settings = buffer.indent_settings();
        let mut leads: Vec<Lead> = Vec::new();
        leads_of(
            rope,
            0..end,
            settings.tab_width(),
            buffer.mode(),
            &mut leads,
        );
        let mut touched = match &edited {
            Some(ranges) => touched(&leads, ranges, rope.len()),
            None => vec![true; leads.len()],
        };
        // A line whose indentation is longer than the scan reads is left as it is, and not
        // asked about, as `indent-region` leaves it.
        let mut index = 0;
        touched.retain(|_| {
            index += 1;
            !leads[index - 1].long
        });
        leads.retain(|lead| !lead.long);
        let columns = columns(rope, settings, rules, &mut leads);
        let cursors = self.cursors_of(id);
        let mut texts = String::new();
        let mut changes: Vec<(Range<usize>, Range<usize>)> = Vec::new();
        let mut lines = 0;
        for ((lead, column), touched) in leads.iter().zip(columns).zip(touched) {
            let Some(column) = column else {
                continue;
            };
            if !touched || is_right(lead, column, settings, recipes) {
                continue;
            }
            if lead.blank && holds_cursor(&cursors, lead.start..lead.start + lead.bytes) {
                continue;
            }
            let from = texts.len();
            push_lead(&mut texts, settings, lead, column, recipes);
            // Past what one edit may insert or change, the rest keep their indentation.
            if texts.len() > REGION_INSERT || changes.len() == MAX_CHANGED_LINES {
                texts.truncate(from);
                break;
            }
            lines += usize::from(!lead.blank);
            changes.push((lead.start..lead.start + lead.bytes, from..texts.len()));
        }
        if changes.is_empty() {
            return None;
        }
        let before = buffer.undo_mark();
        self.replace_leads(id, &texts, changes)?;
        Some(Reindented { before, lines })
    }

    /// Puts the indentations `changes` names into `id`, each a range of its text with the range of
    /// `texts` that goes there, as one edit. None, and nothing changed, if it may not be edited.
    fn replace_leads(
        &mut self,
        id: BufferId,
        texts: &str,
        changes: Vec<(Range<usize>, Range<usize>)>,
    ) -> Option<()> {
        let edits: Vec<_> = changes
            .into_iter()
            .map(|(range, text)| Replacement {
                range,
                text: &texts[text],
            })
            .collect();
        self.apply_edits(id, &edits).ok()
    }
}

/// Whether `buffer` is a LaTeX package or class, by its file's name: program code that its authors lay out by hand, whose
/// lines a save would move by the most (the author, 2027-01-01, ADR 0389). `TAB` and `RET` indent it all the same.
fn is_laid_out_by_hand(buffer: &Buffer) -> bool {
    let extension = buffer.path().and_then(|path| path.extension());
    buffer.mode() == Mode::Latex
        && extension.is_some_and(|extension| {
            extension.eq_ignore_ascii_case("sty") || extension.eq_ignore_ascii_case("cls")
        })
}

/// The column each of `leads` goes to by `rules`, or for a Makefile, which has none, by its
/// recipes' TABs (ADR 0349); none for a line that stays as it is, as every one past the budget.
fn columns(
    rope: &Rope,
    settings: Settings,
    rules: Option<Rules>,
    leads: &mut [Lead],
) -> Vec<Option<usize>> {
    let Some(rules) = rules else {
        return recipe_columns(rope, settings, leads, &mut Budget::with_limit(REGION_LIMIT));
    };
    // Blank lines are asked too, so that the pass reads on from each line to the next.
    let lines: Vec<Line> = leads.iter().map(|lead| Line::Row(lead.row)).collect();
    let mut budget = Budget::with_limit(REGION_LIMIT);
    (rules(rope, settings, &lines, &mut budget).into_iter())
        .map(|answer| match answer {
            Answer::Column(column) => Some(column),
            Answer::Keep => None,
        })
        .collect()
}

/// How many rows `rope` has: an empty last line after a final line break is none.
fn row_count(rope: &Rope) -> usize {
    let last = rope.offset_to_point(rope.len()).row;
    if rope.len() > rope.line_start(last) {
        last + 1
    } else {
        last
    }
}

/// The rows from the start through the last one `range` touches, as [`touched`] counts them.
fn rows_through(rope: &Rope, range: &Range<usize>) -> usize {
    let last = rope.offset_to_point(range.end).row;
    let through = if range.end > range.start && range.end == rope.line_start(last) {
        last
    } else {
        last + 1
    };
    through.min(row_count(rope))
}

/// The most of the first `rows` rows whose reading costs at most `limit`, as [`read_cost`]
/// counts it: the rows past it are not read, and keep their indentation.
fn rows_within(rope: &Rope, rows: usize, limit: usize) -> usize {
    let fits = |end: usize| read_cost(rope, std::slice::from_ref(&(0..end))) <= limit;
    if fits(rows) {
        return rows;
    }
    // What the rows cost grows with their count.
    let (mut low, mut high) = (0, rows);
    while low < high {
        let middle = low + (high - low).div_ceil(2);
        if fits(middle) {
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    low
}

/// Whether each of `leads`, the lines from the buffer's start in order, is one `ranges` touch:
/// from the line a range starts on to the one it ends on, but for the line a range ends at the
/// start of, after a line break it inserted. An empty range, where a deletion was, counts its
/// line, as the whitespace cleanup counts it (ADR 0113). One walk over both, ascending, with no
/// seek: the ranges past the leads are not looked at. `len` is the text's.
fn touched(leads: &[Lead], ranges: &[Range<usize>], len: usize) -> Vec<bool> {
    let mut touched = vec![false; leads.len()];
    // Where the line after lead `at` starts.
    let next_start = |at: usize| leads.get(at + 1).map_or(len + 1, |lead| lead.start);
    let mut at = 0;
    for range in ranges {
        while at < leads.len() && next_start(at) <= range.start {
            at += 1;
        }
        if at == leads.len() {
            break;
        }
        let mut line = at;
        loop {
            touched[line] = true;
            let next = next_start(line);
            let ends_here = range.end < next || (range.end == next && range.end > range.start);
            if ends_here || line + 1 == leads.len() {
                break;
            }
            line += 1;
        }
        at = line;
    }
    touched
}

/// Whether a cursor of `cursors`, ascending, is in `range`, its ends included.
fn holds_cursor(cursors: &[usize], range: Range<usize>) -> bool {
    let at = cursors.partition_point(|&cursor| cursor < range.start);
    cursors.get(at).is_some_and(|&cursor| cursor <= range.end)
}

#[cfg(test)]
mod tests;
