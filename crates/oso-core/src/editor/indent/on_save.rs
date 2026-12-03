//! Reindenting on save (ADR 0216): before the whitespace cleanup and the final newline, a save
//! reindents the lines edited since the file was read or saved, or every line, as `[save]
//! indent` says, by the buffer's mode's rules, as `indent-region` does.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads: it runs on the UI thread,
//! within `indent-region`'s budget, and lines past it keep their indentation.

use std::ops::Range;

use super::leads::{Lead, leads_of, read_cost};
use super::region::{MAX_CHANGED_LINES, REGION_INSERT, REGION_LIMIT, is_right, push_indentation};
use super::reindenting;
use crate::buffer::{BufferId, Replacement};
use crate::editor::{Editor, IndentOnSave};
use crate::indent::{Answer, Budget, LINE_LOOKBACK, Line};
use crate::rope::Rope;

impl Editor {
    /// Sets what a save reindents. It applies from the next save.
    pub fn set_indent_on_save(&mut self, on_save: IndentOnSave) {
        self.indent_on_save = on_save;
    }

    /// Reindents `id` for a save, as the setting says, in a mode with rules to reindent lines
    /// by and a buffer that may be edited: each line answered a column it does not have gets
    /// it, in one edit. A line the rules keep, as inside a string or a heredoc, stays; so does
    /// a blank line with a cursor on it, so the person can save and type on, and every line
    /// past the budget. Returns whether the text changed. It never refuses: the save goes on
    /// whatever it did.
    pub(in crate::editor) fn reindent_for_save(&mut self, id: BufferId) -> bool {
        let Some(buffer) = self.buffer(id) else {
            return false;
        };
        if self.indent_on_save == IndentOnSave::Off || buffer.read_only().is_some() {
            return false;
        }
        let Some(rules) = reindenting(buffer) else {
            return false;
        };
        let rope = buffer.text();
        let runs = match self.indent_on_save {
            IndentOnSave::Off => return false,
            IndentOnSave::Edited => edited_runs(rope, &buffer.edited_ranges()),
            IndentOnSave::All => all_rows(rope),
        };
        let runs = within_budget(rope, runs, REGION_LIMIT - LINE_LOOKBACK);
        if runs.is_empty() {
            return false;
        }
        let settings = buffer.indent_settings();
        let mut leads: Vec<Lead> = Vec::new();
        for run in &runs {
            leads_of(rope, run.clone(), settings.tab_width(), &mut leads);
        }
        // Blank lines are asked too, so that the pass reads on from each line to the next.
        let lines: Vec<Line> = leads.iter().map(|lead| Line::Row(lead.row)).collect();
        let mut budget = Budget::with_limit(REGION_LIMIT);
        let answers = rules(rope, settings, &lines, &mut budget);
        let cursors = self.cursors_of(id);
        let mut texts = String::new();
        let mut changes: Vec<(Range<usize>, Range<usize>)> = Vec::new();
        for (lead, answer) in leads.iter().zip(answers) {
            // Past the budget, an existing line is answered `Keep`.
            let Answer::Column(column) = answer else {
                continue;
            };
            // A line whose indentation is longer than the scan reads is left as it is.
            if lead.long || is_right(lead, column, settings) {
                continue;
            }
            if lead.blank && holds_cursor(&cursors, lead.start..lead.start + lead.bytes) {
                continue;
            }
            let from = texts.len();
            if !lead.blank {
                push_indentation(&mut texts, settings, column);
            }
            // Past what one edit may insert or change, the rest keep their indentation.
            if texts.len() > REGION_INSERT || changes.len() == MAX_CHANGED_LINES {
                texts.truncate(from);
                break;
            }
            changes.push((lead.start..lead.start + lead.bytes, from..texts.len()));
        }
        if changes.is_empty() {
            return false;
        }
        let edits: Vec<_> = changes
            .into_iter()
            .map(|(range, text)| Replacement {
                range,
                text: &texts[text],
            })
            .collect();
        self.apply_edits(id, &edits).is_ok()
    }
}

/// The rows of every line `ranges` touch, as ascending runs apart: from the row a range starts
/// on to the one it ends on, but for the row a range ends at the start of, after a line break it
/// inserted. An empty range, where a deletion was, counts its row, as the whitespace cleanup
/// counts it (ADR 0113).
fn edited_runs(rope: &Rope, ranges: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut runs: Vec<Range<usize>> = Vec::with_capacity(ranges.len());
    for range in ranges {
        let first = rope.offset_to_point(range.start).row;
        let last = rope.offset_to_point(range.end).row;
        let end = if range.end > range.start && range.end == rope.line_start(last) {
            last
        } else {
            last + 1
        };
        match runs.last_mut() {
            Some(run) if first <= run.end => run.end = run.end.max(end),
            _ => runs.push(first..end),
        }
    }
    runs
}

/// Every row of `rope`, as one run: an empty last line after a final line break is none.
fn all_rows(rope: &Rope) -> Vec<Range<usize>> {
    let last = rope.offset_to_point(rope.len()).row;
    let end = if rope.len() > rope.line_start(last) {
        last + 1
    } else {
        last
    };
    std::iter::once(0..end)
        .filter(|rows| !rows.is_empty())
        .collect()
}

/// The first rows of `runs`, in order, whose reading costs at most `limit`, as
/// [`read_cost`] counts it: the rows past it are left out, and keep their indentation.
fn within_budget(rope: &Rope, runs: Vec<Range<usize>>, limit: usize) -> Vec<Range<usize>> {
    let mut kept = Vec::with_capacity(runs.len());
    let mut spent = 0usize;
    for run in runs {
        let cost = read_cost(rope, std::slice::from_ref(&run));
        if spent.saturating_add(cost) <= limit {
            spent += cost;
            kept.push(run);
            continue;
        }
        // The longest start of the run that fits: what it costs grows with its end.
        let left = limit - spent;
        let fits = |end: usize| read_cost(rope, std::slice::from_ref(&(run.start..end))) <= left;
        let (mut low, mut high) = (run.start, run.end);
        while low < high {
            let middle = low + (high - low).div_ceil(2);
            if fits(middle) {
                low = middle;
            } else {
                high = middle - 1;
            }
        }
        if low > run.start {
            kept.push(run.start..low);
        }
        break;
    }
    kept
}

/// Whether a cursor of `cursors`, ascending, is in `range`, its ends included.
fn holds_cursor(cursors: &[usize], range: Range<usize>) -> bool {
    let at = cursors.partition_point(|&cursor| cursor < range.start);
    cursors.get(at).is_some_and(|&cursor| cursor <= range.end)
}

#[cfg(test)]
mod tests;
