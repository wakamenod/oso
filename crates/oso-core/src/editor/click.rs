//! A click in a window's text moves point there (ADR 0183), and a drag selects the region from
//! where the press put point (ADR 0269): the cell under it, read through the rows the frame
//! draws (ADR 0100, ADR 0104), so that wrapped rows, their indent and a window scrolled
//! sideways agree with what the person sees. Its row is the one whose pixels hold it, and its
//! cell the one whose pixels across that row hold it, a scaled line's wider (ADR 0246). A
//! tiled window takes them, and the buffer float's while it shows (ADR 0193).
//!
//! Must not depend on: `command`, `keymap` or the host's window.

use super::Editor;
use crate::display_map::DisplayPoint;
use crate::selection::MarkActive;
use crate::sum_tree::Bias;
use crate::window::{Screen, WindowId};

impl Editor {
    /// Moves point of the window `id`, a tiled one or the buffer float's while it shows, to
    /// the cell that holds pixel `x` of the row that holds pixel `y` of its text area, both
    /// counted from its top left, as a plain motion: one cursor, the region hidden, no mark
    /// pushed, goal cleared; then follows the cursor (and its review pair). False if `id` is
    /// neither.
    ///
    /// Past the end of a line, point goes to its end; past the end of a wrapped row that its
    /// line goes on from, to the last character the row shows; below the last row, to the end
    /// of the buffer; on a character that takes several cells, as a wide one, a tab or an
    /// escape, to its start; on a block's row (ADR 0250), to the end of the line above it.
    pub fn click_point(&mut self, id: WindowId, y: u32, x: u32) -> bool {
        let Some((index, offset)) = self.pointed_offset(id, y, x) else {
            return false;
        };
        let (window, _) = self.window_mut(index);
        let selections = &mut window.selections;
        selections.keep_primary();
        selections.move_primary(offset);
        selections.set_mark_active(MarkActive::Inactive);
        self.follow_pointed(index);
        true
    }

    /// A drag goes on in the window `id`, a tiled one or the buffer float's while it shows:
    /// moves point to the cell [`Editor::click_point`] would put it in, with the region shown
    /// from where point was (ADR 0269). The first move that leaves point's cell sets the mark
    /// there, as `C-SPC` would, and shows the region; later ones keep it. One cursor stays.
    /// False if `id` is neither, or for the cell point is in, which changes nothing.
    pub fn drag_point(&mut self, id: WindowId, y: u32, x: u32) -> bool {
        let Some((index, offset)) = self.pointed_offset(id, y, x) else {
            return false;
        };
        let (window, _) = self.window_mut(index);
        let selections = &mut window.selections;
        let cursor = selections.primary().cursor;
        if offset == cursor {
            return false;
        }
        let shown = selections.mark_active().is_active();
        selections.keep_primary();
        if !shown {
            selections.push_primary_mark(cursor);
            selections.set_mark_active(MarkActive::Active);
        }
        selections.move_primary(offset);
        self.follow_pointed(index);
        true
    }

    /// The index of the window `id` a press may point into, a tiled one or the buffer float's
    /// while it shows, and the offset of the cell under pixel `x` of the row that holds pixel
    /// `y` of its text.
    fn pointed_offset(&self, id: WindowId, y: u32, x: u32) -> Option<(usize, usize)> {
        let mut screen = Screen::default();
        let index = match self.tiled_window_index(id) {
            Some(index) => {
                self.screen_of(id, &mut screen);
                index
            }
            None => {
                let float = self.buffer_float.filter(|float| float.window() == id)?;
                self.buffer_float_layout()?;
                self.buffer_float_screen(&mut screen);
                self.window_index(float.window())?
            }
        };
        let heights = self.row_heights();
        let display = self.shown(&self.windows[index]).drawn();
        let offset = match screen.row_at(y).map(|row| &screen.rows()[row]) {
            None => display.len(),
            Some(shown) => {
                let column = heights.column_at(x, shown.scaled);
                let row = screen.row_at(y).unwrap_or(0);
                if let Some(offset) = self.field_offset_at(id, (row, column)) {
                    return Some((index, offset));
                }
                // Beside an open field, in the rows it adds, is its line.
                if shown.block.is_some_and(|it| it.of_field) {
                    let point = DisplayPoint::new(shown.line, screen.left() + column);
                    return Some((index, display.display_point_to_offset(point, Bias::Left)));
                }
                // A click in a line's prefix goes to its first column there.
                let mut at = screen
                    .origin(shown)
                    .saturating_add(column.saturating_sub(screen.lead(shown)))
                    .max(shown.column);
                if shown.end_column != usize::MAX {
                    // A row its line goes on from ends before the next row's start.
                    at = at.min(shown.end_column.saturating_sub(1).max(shown.column));
                }
                display.display_point_to_offset(DisplayPoint::new(shown.line, at), Bias::Left)
            }
        };
        Some((index, offset))
    }

    /// Follows the cursor of the window at `index` a click or a drag moved.
    pub(super) fn follow_pointed(&mut self, index: usize) {
        if index == self.selected {
            self.follow_cursor();
        } else {
            self.follow_window(index);
        }
    }
}

#[cfg(test)]
#[path = "click_tests.rs"]
mod tests;
