//! What keeps the TAB of a Makefile's recipe lines (ADR 0349), whatever the indentation setting
//! says: `RET`, which starts one with it, `TAB`, `C-M-\` and a save's reindent, which put back a
//! missing one, and `C-x TAB`, which moves what follows it.
//!
//! Must not depend on: `command` or `keymap`; the commands call this.
//!
//! `make` gives a leading TAB its meaning, so every other line is indented with spaces: a tab
//! before a directive after a rule would make it shell code.

use std::borrow::Cow;

use super::leads::{Lead, push_indentation};
use super::newline::{Break, Planned};
use super::{Budget, SCAN, leading, text_of};
use crate::buffer::{Buffer, EditError, Mode, Replacement};
use crate::display_map::TabWidth;
use crate::editor::Editor;
use crate::indent::{self, MakeLine, MakePlace, Settings};
use crate::rope::Rope;

/// Whether `buffer` is a Makefile of the person's, whose recipe lines keep their TAB.
pub(in crate::editor) fn keeps_recipe_tabs(buffer: &Buffer) -> bool {
    buffer.mode() == Mode::Makefile && !buffer.is_internal()
}

impl Editor {
    /// `TAB` in a Makefile: each cursor's line that a recipe lacks the TAB of gets it, in place
    /// of the spaces before it, and a blank line in a recipe too. Every other line stays as it
    /// is. One edit; a cursor inside the indentation of a recipe line goes to its end.
    pub(super) fn makefile_tab(&mut self) -> Result<(), EditError> {
        let (window, buffer) = self.current();
        if let Some(reason) = buffer.read_only() {
            return Err(EditError::ReadOnly(reason));
        }
        let rope = buffer.text();
        let mut rows: Vec<usize> = window
            .selections
            .iter()
            .map(|selection| rope.offset_to_point(selection.cursor).row)
            .collect();
        rows.dedup();
        let ends: Vec<usize> = rows
            .iter()
            .map(|&row| {
                let (start, end) = (rope.line_start(row), rope.line_start(row + 1));
                let breaks = end > start && rope.byte_at(end - 1) == Some(b'\n');
                end - usize::from(breaks)
            })
            .collect();
        let places = indent::makefile_places(rope, &ends, &mut Budget::new());
        let mut edits = Vec::new();
        let mut recipes = Vec::new();
        for (row, place) in rows.into_iter().zip(places) {
            let Some(place) = place.filter(|place| place.in_recipe) else {
                continue;
            };
            let start = rope.line_start(row);
            let bytes = leading(rope, start, buffer.tab_width()).0;
            let tabbed = rope.byte_at(start) == Some(b'\t');
            let lacks = match place.line {
                // The shell reads a joined line's spaces, and `make` takes off only a TAB.
                MakeLine::Recipe if place.goes_on => bytes == 0,
                MakeLine::Blank | MakeLine::Untabbed => !place.goes_on,
                _ => false,
            };
            if lacks && !tabbed && bytes < SCAN {
                edits.push(Replacement {
                    range: start..start + bytes,
                    text: "\t",
                });
            }
            if lacks || tabbed {
                recipes.push(row);
            }
        }
        let id = window.buffer();
        if !edits.is_empty() {
            self.apply_edits(id, &edits)?;
        }
        self.cursors_past_indentation(&recipes);
        Ok(())
    }
}

/// What `RET` inserts at each of `cursors` in a Makefile, given where each breaks its line.
pub(super) fn planned<'a>(
    rope: &Rope,
    breaks: &str,
    cursors: &[usize],
    spots: &[Break],
    budget: &mut Budget,
) -> Vec<Planned<'a>> {
    let ats: Vec<usize> = spots.iter().map(|spot| spot.range.start).collect();
    let places = indent::makefile_places(rope, &ats, budget);
    (cursors.iter().zip(spots).zip(places))
        .map(|((&cursor, spot), place)| Planned {
            text: Cow::Owned(format!("{breaks}{}", new_lead(rope, cursor, spot, place))),
            range: spot.range.clone(),
            back: 0,
        })
        .collect()
}

/// The indentation of the line `RET` starts at `cursor`: a TAB after a rule's line or a recipe's;
/// the line's own, byte for byte, after a backslash and before the line's text; the one of the
/// statement's first line after any other; and none after a blank line, which is the way out of
/// a recipe.
fn new_lead(rope: &Rope, cursor: usize, spot: &Break, place: Option<MakePlace>) -> String {
    let start = rope.line_start(rope.offset_to_point(cursor).row);
    let own = lead(rope, start);
    if cursor <= start + own.len() {
        let blank = matches!(rope.byte_at(spot.range.end), None | Some(b'\n' | b'\r'));
        return if blank { String::new() } else { own };
    }
    let Some(place) = place.filter(|_| !ends_open(rope, spot.range.start)) else {
        return own;
    };
    match place.line {
        MakeLine::Rule => "\t".to_owned(),
        MakeLine::Untabbed if !own.is_empty() => "\t".to_owned(),
        MakeLine::Defined => own,
        _ => lead(rope, place.head),
    }
}

/// The spaces and tabs at `start`, a line's start: none if they are longer than [`SCAN`] reads.
fn lead(rope: &Rope, start: usize) -> String {
    let bytes = leading(rope, start, TabWidth::default()).0;
    if bytes < SCAN {
        text_of(rope, start..start + bytes)
    } else {
        String::new()
    }
}

/// Whether the text before `at` ends with a backslash that no other escapes, which joins the
/// next line to it.
fn ends_open(rope: &Rope, at: usize) -> bool {
    let slashes = (1..=at.min(SCAN))
        .take_while(|back| rope.byte_at(at - back) == Some(b'\\'))
        .count();
    slashes % 2 == 1
}

/// The column each of `leads`, lines of a Makefile in order, goes to for `C-M-\` and a save: one
/// TAB for a recipe line that starts with a space, which it notes in the lead, and none for any
/// other line, which stays as it is. A line at column 0 is one of them, as it may be meant to be
/// outside the recipe. So is every line past the budget.
pub(super) fn recipe_columns(
    rope: &Rope,
    settings: Settings,
    leads: &mut [Lead],
    budget: &mut Budget,
) -> Vec<Option<usize>> {
    let runs = leads.chunk_by(|lead, next| lead.row + 1 == next.row);
    let spans =
        runs.filter_map(|run| Some(run.first()?.start..rope.line_start(run.last()?.row + 1)));
    let untabbed = indent::untabbed_recipe_lines(rope, spans, budget);
    let mut untabbed = untabbed.into_iter().peekable();
    (leads.iter_mut())
        .map(|lead| {
            while untabbed.next_if(|&start| start < lead.start).is_some() {}
            let found = untabbed.next_if_eq(&lead.start).is_some();
            lead.lacks_tab = found && !lead.tabbed && lead.bytes > 0;
            (lead.lacks_tab).then(|| settings.tab_width().get() as usize)
        })
        .collect()
}

/// Adds to `texts` the indentation that takes `lead`, a line of a Makefile, to `column`: after
/// the TAB it starts with or lacks, in `settings`' style, and in spaces for any other line.
pub(super) fn push_after_tab(texts: &mut String, settings: Settings, lead: &Lead, column: usize) {
    if lead.tabbed || lead.lacks_tab {
        texts.push('\t');
        let tab = settings.tab_width().get() as usize;
        push_indentation(texts, settings, column.saturating_sub(tab));
    } else {
        texts.extend(std::iter::repeat_n(' ', column));
    }
}

#[cfg(test)]
mod tests;
