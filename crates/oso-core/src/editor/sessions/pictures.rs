//! The pictures of a transcript's grids as places point goes to (ADR 0325): on a grid's label
//! line the motions go from picture to picture first, and a press on a tile puts its picture at
//! point. The host arranges the tiles; it is asked to draw the label again as point moves.
//!
//! Must not depend on: how a tile is drawn, the pictures' files or the host's threads.

use std::collections::HashMap;

use super::super::Editor;
use super::{NativeAction, SessionRequest};
use crate::buffer::{BufferId, PictureGrid, PictureStep};
use crate::display_map::DisplayPoint;
use crate::selection::MarkActive;
use crate::sum_tree::Bias;
use crate::window::{Screen, WindowId};

impl Editor {
    /// Keeps `grids` as the grids of native session buffer `id`'s blocks, by the blocks' keys,
    /// in place of those it had. A key with no block shows nowhere.
    pub fn set_picture_grids(&mut self, id: BufferId, grids: HashMap<u64, PictureGrid>) {
        if let Some(buffer) = self.buffer_mut(id) {
            buffer.set_picture_grids(grids);
        }
    }

    /// Moves point `n` steps on among the pictures of the grid whose label line it is on, back
    /// if negative, with one cursor and no region, and asks the host to say which it is on.
    /// Returns the steps left past the pictures, which a motion goes on with from where point
    /// is: for [`PictureStep::Picture`] the line's end, or its start going back. `None` off
    /// such a line, and for an agent, which moves point as anywhere.
    pub fn move_among_pictures(&mut self, step: PictureStep, n: isize) -> Option<isize> {
        if self.runs_for_agent() {
            return None;
        }
        let (window, buffer) = self.current();
        let selections = &window.selections;
        if !buffer.is_native_session()
            || selections.len() > 1
            || selections.mark_active().is_active()
        {
            return None;
        }
        let id = window.buffer();
        let display = buffer.display();
        let line = (display.offset_to_display_point(selections.primary().cursor)).row;
        let key = display.block_key_below(line)?;
        let grid = buffer.picture_grid(key)?;
        let (to, left) = grid.walk(step, n);
        let moved = to != grid.at;
        let start = display.display_point_to_offset(DisplayPoint::new(line, 0), Bias::Left);
        let text = buffer.text();
        let row = text.offset_to_point(start).row;
        let place = match step {
            PictureStep::Picture if left > 0 => Some(text.line_end(row)),
            PictureStep::Picture => Some(start),
            PictureStep::Row => moved.then_some(start),
        };
        if let Some(place) = place {
            self.current_mut().0.selections.move_primary(place);
        }
        if moved {
            self.put_picture_at(id, (key, row), to);
        }
        Some(left)
    }

    /// A press at pixel `y` and `x` of the text area of the tiled window `id`, counted from its
    /// top left: on a tile of a grid, its picture goes to point, as a plain motion to the label
    /// line. The label's buffer line then; `None`, and nothing done, anywhere else.
    pub fn press_picture(&mut self, id: WindowId, y: u32, x: u32) -> Option<usize> {
        let index = self.tiled_window_index(id)?;
        let mut screen = Screen::default();
        self.screen_of(id, &mut screen);
        let shown = &screen.rows()[screen.row_at(y)?];
        let key = shown.block?.key;
        let buffer = self.windows[index].buffer();
        let held = self.shown(&self.windows[index]);
        let grid = held.picture_grid(key)?;
        let down = (y + screen.vscroll()).checked_sub(shown.top)?;
        let across = x.checked_sub(cells(grid.column, self.cell_widths()[0]))?;
        let to = grid.tile_at(across, down)?;
        let start =
            (held.display()).display_point_to_offset(DisplayPoint::new(shown.line, 0), Bias::Left);
        let row = held.text().offset_to_point(start).row;
        let selections = &mut self.windows[index].selections;
        selections.keep_primary();
        selections.move_primary(start);
        selections.set_mark_active(MarkActive::Inactive);
        self.follow_pointed(index);
        self.put_picture_at(buffer, (key, row), to);
        Some(row)
    }

    /// Puts picture `to` of the grid `key` below line `line` of buffer `id` at point, and asks
    /// the host to draw its label with that picture's name.
    fn put_picture_at(&mut self, id: BufferId, (key, line): (u64, usize), to: usize) {
        if let Some(buffer) = self.buffer_mut(id) {
            buffer.set_picture_at(key, to);
        }
        self.request_session(SessionRequest::Native {
            buffer: id,
            line,
            action: NativeAction::Picture(to),
        });
    }
}

/// `columns` cells of `width` pixels.
fn cells(columns: usize, width: u32) -> u32 {
    u32::try_from(columns)
        .unwrap_or(u32::MAX)
        .saturating_mul(width)
}

#[cfg(test)]
mod tests;
