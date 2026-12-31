//! What the debugger shows behind the end of a line, in cells that no text is in (ADR 0371): the condition of a
//! breakpoint, and after it the values of variables while the program stands.
//!
//! Must not depend on: `command` or `keymap`, or a debugger; the host says which values a line has.
//!
//! - One is cut at the window's edge, with `›` at its end, and is left out where it has too little room, with
//!   those after it.
//! - Each character is drawn alone: an accent that is a character of its own stands beside its letter, and one
//!   that no eye sees shows as `?`. The prompt and the list have
//!   a condition whole, and the debugger's window a value.
//! - Agents are told nothing of this: the host leaves the cells out of a picture for one.

use std::ops::Range;

use super::super::Editor;
use super::marks::LineValue;
use crate::buffer::{Buffer, Condition};
use crate::display_map::cell;
use crate::frame::{self, CellRect};
use crate::motion;
use crate::window::{Screen, WindowId};

/// The cells left free before each.
const GAP: usize = 2;
/// The fewest cells that one is shown in, if it needs as many.
const FEWEST: usize = 6;
/// What stands before a condition.
const IF: &str = "if ";
/// What stands between a name and its value.
const IS: &str = " = ";
/// The most cells of a value.
const VALUE_CELLS: usize = 24;
/// The mark of a value that changed.
const CHANGED: char = '*';
/// The end of one that is cut.
const CUT: char = '\u{203a}';

/// What a text behind a line is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineEnd {
    /// A condition, or a variable and its value.
    Quiet,
    /// The mark right before a variable whose value changed since the program stood before.
    Changed,
}

/// What a window shows behind its lines, kept from frame to frame so that a frame allocates nothing once they
/// have grown.
#[derive(Debug, Default)]
pub struct LineEndCells {
    /// The cells of each, by row and then column, and its text in `text`.
    pub shown: Vec<(CellRect, Range<usize>, LineEnd)>,
    pub text: String,
}

impl LineEndCells {
    pub fn clear(&mut self) {
        self.shown.clear();
        self.text.clear();
    }
}

impl Editor {
    /// What stands behind the lines in view of the tiled window `id`, as `screen` shows it
    /// ([`Editor::screen_of`]), into `cells`, emptied first. Nothing on a line that an input method composes on,
    /// or that a fold hides.
    pub fn line_end_cells(&self, id: WindowId, screen: &Screen, cells: &mut LineEndCells) {
        cells.clear();
        let Some((window, buffer, regions)) = self.window_in_tree(id) else {
            return;
        };
        let rows = self.debug_rows_of(window.buffer());
        let values = rows.map_or(&[][..], |rows| &rows.values);
        let conditions = buffer.breakpoint_conditions();
        if conditions.is_empty() && values.is_empty() {
            return;
        }
        let area = regions.text;
        let shown = screen.in_view(area.rows);
        let (Some(first), Some(last)) = (shown.first(), shown.last()) else {
            return;
        };
        let display = buffer.drawn();
        let row_of = |offset| display.buffer_point(offset).row;
        let (first, last) = (row_of(first.start), row_of(last.end));
        let mut conditions = in_view(conditions, first, last).iter().peekable();
        let mut values = in_view(values, first, last).iter().peekable();
        loop {
            let next = [
                conditions.peek().map(|(row, _)| *row),
                values.peek().map(|(row, _)| *row),
            ];
            let Some(row) = next.into_iter().flatten().min() else {
                return;
            };
            let condition = conditions.next_if(|(of, _)| *of == row);
            let of_row = values.next_if(|(of, _)| *of == row);
            let Some(at) = end_of(buffer, row, screen, area) else {
                continue;
            };
            let end = area.column + area.columns;
            let mut behind = Behind { cells, at, end };
            let whole = condition.is_none_or(|(_, condition)| behind.condition(condition));
            if whole && let Some((_, values)) = of_row {
                let _all = values.iter().all(|value| behind.value(value));
            }
        }
    }
}

/// Those of `all`, which are by row, from the row `first` to `last`.
fn in_view<T>(all: &[(usize, T)], first: usize, last: usize) -> &[(usize, T)] {
    let from = all.partition_point(|(row, _)| *row < first);
    let to = all.partition_point(|(row, _)| *row <= last);
    &all[from..to.max(from)]
}

/// The cell behind the text of the line `row`, if `screen` shows its end and nothing else is there.
fn end_of(buffer: &Buffer, row: usize, screen: &Screen, area: CellRect) -> Option<CellRect> {
    let (display, text) = (buffer.drawn(), buffer.text());
    if row >= text.line_count() {
        return None;
    }
    let end = text.line_end(row);
    let point = display.offset_to_display_point(end);
    // Behind a fold's sign it would seem to be of the line that shows.
    let start = display.offset_to_display_point(text.line_start(row));
    let hidden = start.column > 0 || motion::line_end(&display, point.row) != end;
    if hidden || screen.preedit().is_some_and(|(at, _)| at.row == point.row) {
        return None;
    }
    frame::cursor_rect(area, screen, point, 1)
}

/// Puts texts one after another behind a line.
struct Behind<'a> {
    cells: &'a mut LineEndCells,
    /// Where the last one ended.
    at: CellRect,
    /// The column past the window's text.
    end: usize,
}

impl Behind<'_> {
    /// Whether all of it had room, as for the next.
    fn condition(&mut self, condition: &Condition) -> bool {
        self.at.column += GAP;
        self.put(IF.chars().chain(condition.as_str().chars()).map(drawn))
    }

    fn value(&mut self, of: &LineValue) -> bool {
        self.at.column += GAP;
        let (value, cut) = fitting(&of.value, VALUE_CELLS);
        let words = of.name.chars().chain(IS.chars()).chain(value.chars());
        let words = words.map(drawn).chain(cut.then_some((CUT, 1)));
        if of.changed {
            // The mark does not stand alone.
            if !self.shows(cells_of(words.clone()), 1) {
                return false;
            }
            self.push([(CHANGED, 1)].into_iter(), LineEnd::Changed);
        }
        self.put(words)
    }

    /// Whether enough shows of a text of `cells` cells, `before` cells further on.
    fn shows(&self, cells: usize, before: usize) -> bool {
        self.end.saturating_sub(self.at.column + before) >= cells.min(FEWEST)
    }

    /// Puts `words`, cut to the room there is. Whether they are whole.
    fn put(&mut self, words: impl Iterator<Item = (char, usize)> + Clone) -> bool {
        let whole = cells_of(words.clone());
        if !self.shows(whole, 0) {
            return false;
        }
        let room = self.end - self.at.column;
        if whole <= room {
            self.push(words, LineEnd::Quiet);
            return true;
        }
        let mut left = room - 1;
        let fit = words.take_while(|(_, cells)| {
            let fits = *cells <= left;
            left = left.saturating_sub(*cells);
            fits
        });
        self.push(fit.chain([(CUT, 1)]), LineEnd::Quiet);
        false
    }

    fn push(&mut self, words: impl Iterator<Item = (char, usize)>, kind: LineEnd) {
        let from = self.cells.text.len();
        let mut columns = 0;
        for (c, cells) in words {
            self.cells.text.push(c);
            columns += cells;
        }
        let its = CellRect { columns, ..self.at };
        let text = from..self.cells.text.len();
        self.cells.shown.push((its, text, kind));
        self.at.column += columns;
    }
}

fn cells_of(words: impl Iterator<Item = (char, usize)>) -> usize {
    words.map(|(_, cells)| cells).sum()
}

/// `c` as it is drawn here, and its cells.
fn drawn(c: char) -> (char, usize) {
    if c.is_ascii_graphic() || c == ' ' {
        return (c, 1);
    }
    match cell::classify(c.encode_utf8(&mut [0; 4])) {
        (cell::CellKind::Text, cells @ 1..) => (c, cells),
        _ => ('?', 1),
    }
}

/// The start of `text` that takes at most `most` cells with a sign of the cut, and whether it is cut.
fn fitting(text: &str, most: usize) -> (&str, bool) {
    let (mut cells, mut end) = (0, 0);
    for (at, c) in text.char_indices() {
        cells += drawn(c).1;
        if cells > most {
            return (&text[..end], true);
        }
        if cells < most {
            end = at + c.len_utf8();
        }
    }
    (text, false)
}

#[cfg(test)]
mod tests;
