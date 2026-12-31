//! The conditions of breakpoints as a window shows them (ADR 0371): behind the end of their lines, in cells
//! that no text is in.
//!
//! Must not depend on: `command` or `keymap`, or a debugger.
//!
//! - One is cut at the window's edge, with `›` at its end, and is left out where it has too little room.
//! - A cell is drawn for each character, in plain ASCII alone, so any other shows as `?`. The prompt and the
//!   list have the condition whole.
//! - Agents are told nothing of this: the host leaves the cells out of a picture for one.

use std::ops::Range;

use super::super::Editor;
use crate::frame::{self, CellRect};
use crate::motion;
use crate::window::{Screen, WindowId};

/// The cells left free between a line and its condition.
const GAP: usize = 2;
/// The fewest cells that a condition is shown in.
const FEWEST: usize = 6;
/// What stands before a condition.
const IF: &str = "if ";
/// The end of one that is cut.
const CUT: char = '\u{203a}';

/// The conditions a window shows, kept from frame to frame so that a frame allocates nothing once they have grown.
#[derive(Debug, Default)]
pub struct ConditionCells {
    /// The cells of each, a character each, by row, and its text in `text`.
    pub shown: Vec<(CellRect, Range<usize>)>,
    pub text: String,
}

impl ConditionCells {
    pub fn clear(&mut self) {
        self.shown.clear();
        self.text.clear();
    }
}

impl Editor {
    /// The conditions of the breakpoints in view of the tiled window `id`, as `screen` shows it
    /// ([`Editor::screen_of`]), into `cells`, emptied first. None on a line that an input method composes on, or
    /// that a fold hides.
    pub fn condition_cells(&self, id: WindowId, screen: &Screen, cells: &mut ConditionCells) {
        cells.clear();
        let Some((_, buffer, regions)) = self.window_in_tree(id) else {
            return;
        };
        let conditions = buffer.breakpoint_conditions();
        let area = regions.text;
        let rows = screen.in_view(area.rows);
        let (Some(first), Some(last)) = (rows.first(), rows.last()) else {
            return;
        };
        if conditions.is_empty() {
            return;
        }
        let display = buffer.drawn();
        let text = buffer.text();
        let row_of = |offset| display.buffer_point(offset).row;
        let from = conditions.partition_point(|(row, _)| *row < row_of(first.start));
        let to = conditions.partition_point(|(row, _)| *row <= row_of(last.end));
        for (row, condition) in &conditions[from..to.max(from)] {
            let end = text.line_end(*row);
            let point = display.offset_to_display_point(end);
            // Behind a fold's sign it would seem to be of the line that shows.
            let hidden = display
                .offset_to_display_point(text.line_start(*row))
                .column
                > 0
                || motion::line_end(&display, point.row) != end;
            if hidden || screen.preedit().is_some_and(|(at, _)| at.row == point.row) {
                continue;
            }
            let Some(at) = frame::cursor_rect(area, screen, point, 1) else {
                continue;
            };
            let column = at.column + GAP;
            let room = (area.column + area.columns).saturating_sub(column);
            let start = cells.text.len();
            let cut = put(&mut cells.text, condition.as_str(), room);
            if cut < FEWEST.min(IF.len() + condition.as_str().chars().count()) {
                cells.text.truncate(start);
                continue;
            }
            let its = CellRect {
                column,
                columns: cut,
                ..at
            };
            cells.shown.push((its, start..cells.text.len()));
        }
    }
}

/// Adds `condition` to `out` in at most `room` characters, and says in how many.
fn put(out: &mut String, condition: &str, room: usize) -> usize {
    let whole = IF.len() + condition.chars().count();
    let plain = |c: char| {
        if c == ' ' || c.is_ascii_graphic() {
            c
        } else {
            '?'
        }
    };
    let all = IF.chars().chain(condition.chars().map(plain));
    if whole <= room {
        out.extend(all);
        return whole;
    }
    let Some(before) = room.checked_sub(1) else {
        return 0;
    };
    out.extend(all.take(before));
    out.push(CUT);
    room
}

#[cfg(test)]
mod tests;
