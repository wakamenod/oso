//! The search card under `[ui] messages = "toast"` (ADR 0301, B2): isearch's and
//! query-replace's line in a one-row card at the bottom of the card anchor (ADR 0315), or at
//! its top while the primary cursor is on that row, so that it covers no match. What an input
//! method composes in a search is drawn in it, and its cursor area is there (ADR 0158).
//!
//! Must not depend on: `command`, `keymap` or the host's window.

use std::ops::Range;

use super::Editor;
use crate::frame::{CellRect, FloatFamily, PixelGrid};

/// The cells a card's panel takes at each side of its line: its edge's and its padding's.
const SIDE: usize = 2;

impl Editor {
    /// `[ui] messages = "toast"`, as the host's settings say: isearch's and query-replace's
    /// line reads in the search card, and the frame has no echo area (ADR 0301, B2). It is laid
    /// out again, as on a resize, if this changed.
    pub fn set_toasts(&mut self, on: bool) {
        if self.toasts != on {
            self.toasts = on;
            self.frame.set_echo_area(!on);
            self.set_frame_size(self.frame.size());
        }
    }

    /// Whether `[ui] messages = "toast"` holds, as [`Editor::set_toasts`] last said.
    pub fn toasts(&self) -> bool {
        self.toasts
    }

    /// The cells of the search card's line, while it shows: under toasts, while isearch or
    /// query-replace is under way. The card's panel is a column wider at each side, as the key
    /// list's is. It is at the card anchor's bottom, or at its top while the primary cursor is
    /// on that row (ADR 0301, B2b); over a selected page with no buffer float, on the page's
    /// ask line (ADR 0323).
    pub fn search_card(&self) -> Option<CellRect> {
        if !self.toasts || (self.isearch.is_none() && self.replace().is_none()) {
            return None;
        }
        if self.buffer_float_layout().is_none() && self.tiled().1.is_page() {
            return self.ask_line();
        }
        let anchor = self.float_anchor(FloatFamily::Card);
        if anchor.rows == 0 || anchor.columns <= 2 * SIDE {
            return None;
        }
        let bottom = anchor.row + anchor.rows - 1;
        let row = if self
            .primary_frame_rows()
            .is_some_and(|rows| rows.contains(&bottom))
        {
            // Below the frame's top edge where the anchor starts at it, as a toast is.
            anchor.row + usize::from(anchor.row == 0 && anchor.rows > 1)
        } else {
            bottom
        };
        Some(CellRect {
            row,
            column: anchor.column + SIDE,
            rows: 1,
            columns: anchor.columns - 2 * SIDE,
        })
    }

    /// `grid` on the grid the search card is drawn on, the card anchor's (ADR 0298), or the
    /// page's on its ask line.
    pub(super) fn search_card_grid(&self, grid: PixelGrid) -> PixelGrid {
        if let Some(line) = self.ask_line() {
            return self.frame.grid_of(grid, line);
        }
        match self.frame.cards() {
            Some(_) => grid.with_origin(self.float_origin(FloatFamily::Card)),
            None => grid,
        }
    }

    /// The frame's rows the primary cursor's row takes in the selected window, a scaled
    /// line's more than one. `None` while it is out of view.
    fn primary_frame_rows(&self) -> Option<Range<usize>> {
        let (window, buffer) = self.current();
        let display = buffer.display();
        let heights = self.row_heights();
        // A composition in a search is the card's, not the cursor's.
        let place = window.cursor_px((&display, heights), None)?;
        let text = i64::from(heights.row(false)).max(1);
        let bottom = place.top + i64::from(place.height) - 1;
        let [first, last] = [place.top, bottom].map(|px| (px.max(0) / text) as usize);
        let region = self.selected_region();
        Some(region.row + first..region.row + last + 1)
    }
}

#[cfg(test)]
mod tests;
