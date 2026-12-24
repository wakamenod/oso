//! What keeps a recipe's own indentation in a Justfile (ADR 0349): `RET` copies it byte for
//! byte, as `just` refuses a recipe that mixes spaces and TABs, and `TAB` takes a line to it.
//!
//! Must not depend on: `command` or `keymap`; the commands call this.

use std::borrow::Cow;

use super::newline::{Break, Planned};
use super::{Budget, SCAN, leading, text_of};
use crate::buffer::{Buffer, EditError, Mode, Replacement};
use crate::editor::Editor;
use crate::indent::{self, JustPlace, Settings};
use crate::rope::Rope;

/// Whether `buffer` is a Justfile of the person's.
pub(super) fn is_justfile(buffer: &Buffer) -> bool {
    buffer.mode() == Mode::Just && !buffer.is_internal()
}

impl Editor {
    /// `TAB` in a Justfile, on each cursor's line: one in brackets goes where the rules say; a
    /// blank line under a recipe goes to the recipe's indentation, and so does a shallower one of
    /// the recipe. A line with text at column 0 goes in only while the recipe has no body, as it
    /// may be the next recipe's header. Every other line stays as it is. One edit; a cursor
    /// inside the indentation of a line of these goes to its end.
    pub(super) fn justfile_tab(&mut self) -> Result<(), EditError> {
        let (window, buffer) = self.current();
        if let Some(reason) = buffer.read_only() {
            return Err(EditError::ReadOnly(reason));
        }
        let rope = buffer.text();
        let settings = buffer.indent_settings();
        let mut rows: Vec<usize> = (window.selections.iter())
            .map(|selection| rope.offset_to_point(selection.cursor).row)
            .collect();
        rows.dedup();
        let starts: Vec<usize> = rows.iter().map(|&row| rope.line_start(row)).collect();
        let mut budget = Budget::new();
        let places = indent::just_places(rope, settings, &starts, &mut budget);
        let mut leads: Vec<(usize, usize, String)> = Vec::new();
        let (mut bracketed, mut answered) = (Vec::new(), Vec::new());
        for ((row, start), place) in rows.into_iter().zip(starts).zip(places) {
            let (bytes, column) = leading(rope, start, buffer.tab_width());
            let blank = matches!(rope.byte_at(start + bytes), None | Some(b'\n' | b'\r'));
            let lead = match place {
                Some(JustPlace::Brackets) => {
                    bracketed.push(row);
                    continue;
                }
                Some(JustPlace::Header) => settings.indentation(settings.indent_size()),
                Some(JustPlace::Body(lead)) if blank || bytes > 0 => lead,
                _ => continue,
            };
            if bytes >= SCAN {
                continue;
            }
            answered.push(row);
            let target = indent::indentation([lead.as_str()], buffer.tab_width()).1;
            let same = || text_of(rope, start..start + bytes) == lead;
            if column < target || column == target && !same() {
                leads.push((start, bytes, lead));
            }
        }
        let id = window.buffer();
        let edits: Vec<Replacement> = (leads.iter())
            .map(|(start, bytes, lead)| Replacement {
                range: *start..start + bytes,
                text: lead,
            })
            .collect();
        if !edits.is_empty() {
            self.apply_edits(id, &edits)?;
        }
        answered.extend(self.reindent_rows(indent::just, &bracketed, &mut budget)?);
        answered.sort_unstable();
        self.cursors_past_indentation(&answered);
        Ok(())
    }
}

/// Puts a recipe's own indentation in what `RET` inserts, `planned`, at each of `cursors`: the
/// one of the line left, byte for byte, in a recipe, and past the rules' reach. In a string and
/// in brackets, after a header and outside recipes, the rules' answer stands.
pub(super) fn copy_leads(
    rope: &Rope,
    settings: Settings,
    breaks: &str,
    cursors: &[usize],
    spots: &[Break],
    planned: &mut [Planned<'_>],
    budget: &mut Budget,
) {
    let ats: Vec<usize> = spots.iter().map(|spot| spot.range.start).collect();
    let places = indent::just_places(rope, settings, &ats, budget);
    for (((&cursor, spot), place), planned) in cursors.iter().zip(spots).zip(places).zip(planned) {
        let start = rope.line_start(rope.offset_to_point(cursor).row);
        let bytes = leading(rope, start, settings.tab_width()).0;
        let copies = match place {
            // Before the line's text, that text is what goes to the new line.
            Some(JustPlace::Header) => cursor <= start + bytes,
            Some(JustPlace::Body(_)) | None => true,
            Some(_) => false,
        };
        if copies && bytes < SCAN {
            *planned = Planned {
                text: Cow::Owned(format!("{breaks}{}", text_of(rope, start..start + bytes))),
                range: spot.range.clone(),
                back: 0,
            };
        }
    }
}

#[cfg(test)]
mod tests;
