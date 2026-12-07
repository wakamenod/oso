//! Where a screen's rows are in pixels (ADR 0246): each row's top, from the first row's, and its
//! height, by the kind of row it is, and the row a pixel is in, for a click.
//!
//! Must not depend on: `editor`, `command` or anything that draws.
//!
//! Rows of one height, as a buffer with no taller row has, cost a pass of an addition a row in
//! view, and a click a search over them.

use std::ops::Range;

use super::{Screen, Window};
use crate::display_map::wrap_map::RowHeights;
use crate::display_map::{DisplaySnapshot, Preedit};
use crate::motion;

impl Screen {
    /// Gives each row its top and height: a block's row keeps the block's, the others a row of
    /// text's, a scaled line's taller (ADR 0246).
    pub(super) fn place(&mut self) {
        let heights = self.heights;
        let mut top = 0_u32;
        for row in &mut self.rows {
            row.top = top;
            if row.block.is_none() {
                row.height = heights.row(row.scaled);
            }
            top = top.saturating_add(row.height);
        }
    }

    /// The index of the row that holds pixel `y`, counted from the window's top, which is
    /// [`Screen::vscroll`] below the first row's: a row's top pixel is its own. `None` past the
    /// last row's bottom. A search, so it costs no more with more rows.
    pub fn row_at(&self, y: u32) -> Option<usize> {
        let y = y.saturating_add(self.vscroll);
        let index = self
            .rows
            .partition_point(|row| row.top <= y)
            .checked_sub(1)?;
        let row = &self.rows[index];
        (y - row.top < row.height).then_some(index)
    }

    /// Where the rows `rows` are, counted from the window's top as [`Screen::row_at`] counts:
    /// the first's top, negative where [`Screen::vscroll`] puts it above the window, and the
    /// pixels from there to the last's bottom (ADR 0246). A row past the last is a row of text's
    /// height below it, as the frame's cells under the last row are. `None` for no rows.
    /// What the cursor's box, fills, marks and labels take of a window's text, by their rows.
    pub fn span_px(&self, rows: Range<usize>) -> Option<(i64, u32)> {
        let last = rows.end.checked_sub(1).filter(|&last| last >= rows.start)?;
        let (top, bottom) = (self.edge_px(rows.start).0, self.edge_px(last).1);
        let height = u32::try_from(bottom - top).unwrap_or(u32::MAX);
        Some((top - i64::from(self.vscroll), height))
    }

    /// The top and the bottom of row `index` from the first row's top, past the last row at a
    /// row of text's height each.
    fn edge_px(&self, index: usize) -> (i64, i64) {
        if let Some(row) = self.rows.get(index) {
            let top = i64::from(row.top);
            return (top, top + i64::from(row.height));
        }
        let text = i64::from(self.heights.text_row());
        let end = self
            .rows
            .last()
            .map_or(0, |row| i64::from(row.top) + i64::from(row.height));
        let past = (index - self.rows.len()) as i64;
        (end + past * text, end + (past + 1) * text)
    }
}

/// Where a frame shows the primary cursor ([`Window::cursor_px`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CursorPx {
    /// The index of its row among the screen's, and the row's origin and lead, as
    /// [`Window::cursor_place`] gives them.
    pub(crate) row: usize,
    pub(crate) origin: usize,
    pub(crate) lead: usize,
    /// The row's top from the window's top, negative where a `vscroll` puts it above the
    /// window, and its height, as [`Screen::span_px`] gives them for the screen's row.
    pub(crate) top: i64,
    pub(crate) height: u32,
    /// Whether its line is drawn at a scale, whose cells are wider (ADR 0246).
    pub(crate) scaled: bool,
}

impl Window {
    /// [`Window::cursor_place`] with the pixels of the cursor's row, as the screen
    /// [`Window::screen_into`] makes places it, without building it: with no blocks the row's
    /// index times a row of text's height; with blocks a seek to its line's first row and to the
    /// screen's, whose rows before the cursor's on its line are rows of text, with a preedit too.
    pub(crate) fn cursor_px(
        &self,
        (display, heights): (&DisplaySnapshot, RowHeights),
        preedit: Option<&Preedit>,
    ) -> Option<CursorPx> {
        let (row, origin, lead) = self.cursor_place((display, heights), preedit)?;
        let cursor = self.selections.primary().cursor.min(display.len());
        let line = display.offset_to_display_point(cursor).row;
        let scaled = display.line_scaled(line);
        let text = i64::from(heights.row(scaled));
        let rows = self.rows(display);
        let top = if rows.has_tall_rows() {
            let (first, above, _) = self
                .px_rows(display, heights)
                .shown(self.top_px(display, heights));
            let line_row = rows.row_of(motion::line_start(display, line)).max(first);
            // The cursor's row among its line's, those before it rows of text at its scale.
            let within = row.checked_sub(line_row - first)?;
            let px = |y| rows.top(y, heights) as i64;
            px(line_row) - px(first) + within as i64 * text - i64::from(above)
        } else {
            row as i64 * text
        };
        Some(CursorPx {
            row,
            origin,
            lead,
            top,
            height: heights.row(scaled),
            scaled,
        })
    }
}
