//! The wheel and trackpad scrolling a tiled window's view sideways, as far as the rows in view
//! need (ADR 0112), where nothing wraps (ADR 0100, ADR 0104).
//!
//! Must not depend on: `command` or `keymap`; the rule it applies is a pure function.

use crate::display_map::DisplaySnapshot;
use crate::editor::{Editor, Preedit};
use crate::window::{self, Scroll, ViewTop, Window, WindowId};

/// Scrolls `window`, a prompt's, back where it leaves blank cells after its answer, with
/// `preedit` in it, or, while it wraps, blank rows below it, so that an answer that fits again,
/// as after a composition or a deletion, shows whole.
pub(super) fn back_to_the_end(
    window: &mut Window,
    display: &DisplaySnapshot,
    preedit: Option<&Preedit>,
) {
    let scroll = window.scroll();
    let rows = window.rows(display);
    if rows.wrapped() {
        let last = rows.count().saturating_sub(window.size().rows.max(1));
        if window.top_row(display) > last {
            let top = ViewTop { row: last, left: 0 };
            window.set_view_top(top, display);
        }
        return;
    }
    if scroll.left == 0 {
        return;
    }
    let row = window.cursor_point(display).row;
    // And a cell for the cursor at its end.
    let cells = display.row_cells(row) + preedit.map_or(0, Preedit::cells) + 1;
    let left = cells.saturating_sub(window.size().columns);
    if left < scroll.left {
        window.set_scroll(Scroll { left, ..scroll });
    }
}

impl Editor {
    /// Scrolls the view of the tiled window `id` by `columns` (toward the ends of lines if
    /// positive), for the mouse wheel and trackpad, as far as the rows in view need, without
    /// selecting it (ADR 0112). Cursors stay, even out of view, and the next command in that
    /// window, or one that moves it, brings the view back. A short row may not reach the view
    /// at all, so no place in view would do. Returns whether the view moved: never for a
    /// window that is not tiled.
    pub fn scroll_view_sideways(&mut self, id: WindowId, columns: isize) -> bool {
        let Some(index) = self.tiled_window_index(id) else {
            return false;
        };
        let heights = self.row_heights();
        let (window, buffer) = self.window_mut(index);
        let display = buffer.drawn();
        if window.rows(&display).wrapped() {
            // Nothing scrolls sideways while the buffer wraps (ADR 0100), but a window too
            // narrow to wrap does (ADR 0104).
            return false;
        }
        let scroll = window.scroll();
        // Unwrapped, as nothing scrolls sideways while wrapped: a view row is a line.
        let top = window.top_row(&display);
        let size = window.size();
        // How wide a row must be to go all the way, so that the search can stop
        // there. Going left needs no row at all.
        let wanted = scroll
            .left
            .saturating_add(columns.unsigned_abs())
            .saturating_add(size.columns);
        let mut widest = 0;
        // A scaled line's row holds fewer of its wider cells, so it needs as many more columns
        // of the view's to show its end (ADR 0246).
        let fewer = size.columns - heights.columns(size.columns).scaled.min(size.columns);
        if columns > 0 {
            let rows = window.rows(&display);
            for row in top..top.saturating_add(size.rows) {
                // A line's row; a block's holds no text (ADR 0250).
                let line = match rows.has_blocks() {
                    true if rows.text_row(row, false) != row => continue,
                    true => display.offset_to_display_point(rows.start(row)).row,
                    false => rows.line_at(row).0,
                };
                let cells = display.row_cells(line);
                let cells = match display.line_scaled(line) {
                    true => cells.saturating_add(fewer),
                    false => cells,
                };
                widest = widest.max(cells);
                if widest >= wanted {
                    break;
                }
            }
        }
        let left = window::wheel_sideways(scroll.left, size, widest, columns);
        window.set_scroll(Scroll { left, ..scroll });
        let moved = left != scroll.left;
        if moved {
            self.wheel_pair(id, true);
        }
        moved
    }
}
