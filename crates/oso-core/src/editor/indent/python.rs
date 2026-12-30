//! Python's keys (ADR 0347), and Haskell's (ADR 0375), whose indentation is what a program means too: `TAB`, which cycles each cursor's line through the levels it could
//! take; `DEL` in a line's indentation, which goes back to the level before; and what `RET` does
//! to a line that starts with Python's `else` or its kin, and to one it only pushes down.
//!
//! Must not depend on: `command` or `keymap`; the commands call this.
//!
//! No key keeps a state for the next, as YAML's `TAB` keeps none. A line whose places cannot be
//! told, inside a string or past the reach or the budget, keeps its indentation, and `DEL`
//! deletes there as in any other mode.

use std::ops::Range;

use super::newline::Break;
use super::yaml::next_stop;
use super::{Budget, blanks_before, leading, margin, text_of};
use crate::buffer::{Buffer, EditError, Mode};
use crate::display_map::TabWidth;
use crate::editor::Editor;
use crate::indent::{self, Answer, PlacesOf, Settings};
use crate::rope::Rope;

/// What tells the columns a line of `mode` could take, in the modes whose indentation is what the
/// program means.
pub(super) fn places_in(mode: Mode) -> Option<PlacesOf> {
    match mode {
        Mode::Python => Some(indent::python_places),
        Mode::Haskell => Some(indent::haskell_places),
        Mode::LiterateHaskell => Some(indent::literate_places),
        _ => None,
    }
}

/// [`places_in`] of the person's own `buffer`.
pub(super) fn places_of(buffer: &Buffer) -> Option<PlacesOf> {
    places_in(buffer.mode()).filter(|_| !buffer.is_internal())
}

impl Editor {
    /// `TAB` in Python and Haskell: each cursor's line goes to the next of its stops, and a line at none of
    /// them to the first, in Python the deepest. One edit; a cursor inside the indentation of a line cycled
    /// goes to its end.
    pub(super) fn tab_through(&mut self, places: PlacesOf) -> Result<(), EditError> {
        let (window, buffer) = self.current();
        if let Some(reason) = buffer.read_only() {
            return Err(EditError::ReadOnly(reason));
        }
        let rope = buffer.text();
        let settings = buffer.indent_settings();
        let mut rows: Vec<usize> = window
            .selections
            .iter()
            .map(|selection| rope.offset_to_point(selection.cursor).row)
            .collect();
        rows.dedup();
        let places = places(rope, settings, &rows, &mut Budget::new());
        let columns: Vec<(usize, usize)> = rows
            .into_iter()
            .zip(places)
            .filter_map(|(row, places)| {
                let now = leading(rope, margin(buffer.mode(), rope, row), settings.tab_width()).1;
                Some((row, next_stop(&places?.stops, now)?))
            })
            .collect();
        self.set_columns(&columns)?;
        let cycled: Vec<usize> = columns.into_iter().map(|(row, _)| row).collect();
        self.cursors_past_indentation(&cycled);
        Ok(())
    }

    /// Before `RET` leaves `rows`, ascending, each of which may start with a clause's word: one at
    /// no block that can take it goes to the nearest that can.
    pub(super) fn place_python_clauses(
        &mut self,
        rows: &[usize],
        budget: &mut Budget,
    ) -> Result<(), EditError> {
        let buffer = self.current().1;
        let rope = buffer.text();
        let settings = buffer.indent_settings();
        let columns: Vec<(usize, usize)> = rows
            .iter()
            .zip(indent::python_places(rope, settings, rows, budget))
            .filter_map(|(&row, places)| {
                let clause = places?.clause;
                let now = leading(rope, rope.line_start(row), settings.tab_width()).1;
                let nearest = clause.first().filter(|_| !clause.contains(&now));
                nearest.map(|&column| (row, column))
            })
            .collect();
        self.set_columns(&columns)
    }

    /// For `DEL` in Python and Haskell: for each cursor of the selected window, in order, what it replaces
    /// and with what, if it is in its line's indentation, where it goes back to the level
    /// before. None for a cursor `DEL` deletes at as everywhere, and nothing at all in another
    /// mode.
    pub fn deletes_to_level(&self) -> Vec<Option<(Range<usize>, String)>> {
        let (window, buffer) = self.current();
        let Some(places) = places_of(buffer) else {
            return Vec::new();
        };
        let rope = buffer.text();
        let settings = buffer.indent_settings();
        // Each cursor's row and its line's start, if only blanks are between: the first on the
        // line, so that no two replace the same blanks.
        let mut before = None;
        let cursors: Vec<Option<(usize, Range<usize>)>> = window
            .selections
            .iter()
            .map(|selection| {
                let at = selection.cursor;
                let row = rope.offset_to_point(at).row;
                let start = margin(buffer.mode(), rope, row);
                let first = before.replace(row) != Some(row);
                let blank = at > start && blanks_before(rope, at, start) == at - start;
                (first && blank).then_some((row, start..at))
            })
            .collect();
        let rows: Vec<usize> = cursors.iter().flatten().map(|&(row, _)| row).collect();
        let mut places = places(rope, settings, &rows, &mut Budget::new()).into_iter();
        cursors
            .into_iter()
            .map(|cursor| {
                let (_, blanks) = cursor?;
                let levels = places.next()??.levels;
                Some(back_to_level(rope, blanks, &levels, settings.tab_width()))
            })
            .collect()
    }
}

/// What takes `blanks`, a line's indentation before a cursor, back to the deepest of `levels`
/// before where it reaches: the blanks past that column, and the spaces that make up for a tab
/// across it.
fn back_to_level(
    rope: &Rope,
    blanks: Range<usize>,
    levels: &[usize],
    tab_width: TabWidth,
) -> (Range<usize>, String) {
    let text = text_of(rope, blanks.clone());
    let now = indent::indentation([text.as_str()], tab_width).1;
    let shallower = levels.iter().copied().filter(|&level| level < now);
    let level = shallower.max().unwrap_or(0);
    // Every blank is one byte, and each reaches further than the one before.
    let mut column = 0;
    let mut kept = 0;
    for byte in text.bytes() {
        let next = match byte {
            b'\t' => tab_width.next_stop(column),
            _ => column + 1,
        };
        if next > level {
            break;
        }
        column = next;
        kept += 1;
    }
    (blanks.start + kept..blanks.end, " ".repeat(level - column))
}

/// The answer for the new line `RET` starts at `spot`, given the rules' `answer`: in Python and Haskell, a
/// line whose text is pushed down whole, with only blanks before the cursor, keeps its column, as
/// its indentation is what it means.
pub(super) fn pushed_down(
    rope: &Rope,
    settings: Settings,
    mode: Mode,
    spot: &Break,
    answer: Answer,
) -> Answer {
    let start = margin(mode, rope, rope.offset_to_point(spot.range.start).row);
    let text_after = !matches!(rope.byte_at(spot.range.end), None | Some(b'\n' | b'\r'));
    if places_in(mode).is_none()
        || answer == Answer::Keep
        || spot.range.start > start
        || !text_after
    {
        return answer;
    }
    Answer::Column(leading(rope, start, settings.tab_width()).1)
}

/// The deepest place line `row` of `code`, a src block's whose lines have `places`, could take, if it has text: a
/// blank one goes where the rules put a new line.
pub(super) fn deepest(
    places: PlacesOf,
    code: &Rope,
    settings: Settings,
    row: usize,
    budget: &mut Budget,
) -> Option<usize> {
    let start = code.line_start(row);
    let text = start + leading(code, start, settings.tab_width()).0;
    if matches!(code.byte_at(text), None | Some(b'\n' | b'\r')) {
        return None;
    }
    let places = places(code, settings, &[row], budget).pop()??;
    places.stops.first().copied()
}

#[cfg(test)]
mod tests;
