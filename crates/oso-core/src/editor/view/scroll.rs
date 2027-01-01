//! Scrolling a window on its own: the wheel and trackpad, `C-v` and `M-v` by screens or lines,
//! and `C-l`, in the selected window or another tiled one (ADR 0040, ADR 0058, ADR 0112,
//! ADR 0190), and the middle row a jump to a place out of view lands on (ADR 0317). Where a window's rows have blocks among them, by pixels, with a `vscroll` into a
//! unit taller than the window, or into any of a transcript's (ADR 0246, PR 3; `window/vscroll.rs`).
//!
//! Must not depend on: `command` or `keymap`, or the host's window. The rules for scrolling
//! are pure functions over a window's rows, and this applies them to the state.

use crate::display_map::DisplaySnapshot;
use crate::display_map::wrap_map::RowHeights;
use crate::editor::Editor;
use crate::editor::cells::tables::past_names;
use crate::motion::Edge;
use crate::window::{self, PxRows, Recenter, TopPx, ViewTop, Window, WindowId};

impl Editor {
    /// Scrolls the view of the tiled window `id` by `rows` (down toward the end if positive),
    /// for the mouse wheel and trackpad, without selecting it (ADR 0112). Cursors left outside
    /// the view move to its nearest row, as in Emacs, so that every window's cursor stays in
    /// its view, but not in the selected window while a preedit is shown: the commit goes
    /// where the composition started, and the next command brings the view back (ADR 0069).
    /// Returns whether the view moved: never for a window that is not tiled.
    ///
    /// While a prompt is open, the cursors of the window beneath it stay, so that what the
    /// prompt's command acts on does not move (ADR 0072); they follow once it closes.
    pub fn scroll_view(&mut self, id: WindowId, rows: isize) -> bool {
        let Some(index) = self.tiled_window_index(id) else {
            return false;
        };
        self.wheel_at(index, rows)
    }

    /// [`Editor::scroll_view`] for the window at `index`, tiled or a buffer float's (ADR 0193).
    pub(in crate::editor) fn wheel_at(&mut self, index: usize, rows: isize) -> bool {
        let id = self.windows[index].id();
        let cursors_stay = self.cursors_stay(index);
        // The wheel's budget, all of it for the window it scrolls (ADR 0112).
        self.refill_wraps();
        self.pass_wrap_budget(index);
        // Cursors it leaves go to the rows above the composer's float (ADR 0308, as amended).
        let moved = self.above_float(index, |editor| editor.wheel_view(index, rows, cursors_stay));
        // The other window of its pair scrolls with it (ADR 0122).
        if moved {
            self.wheel_pair(id, false);
        }
        // Also where nothing moves: a hidden composer may have uncovered the last row (ADR 0308).
        if rows > 0 && !cursors_stay {
            self.reach_native_end(index);
            // At the end under the composer's float, its last row shows above it (ADR 0308).
            if self.end_room(index) > 0 {
                self.follow_window(index);
            }
        }
        moved
    }

    /// Lays the frame out again as a composer's float comes over window `host`, if any. Scrolled
    /// back, its view stays where the person reads: the cursor goes to the last row above the
    /// float if it was under it, as the wheel leaves it. Following the end the view gives the
    /// float its rows, and with a region or more cursors, which stay, it shows the cursor (ADR
    /// 0308, "Called and put away, as amended").
    pub(in crate::editor) fn lay_out_under_float(&mut self, host: Option<WindowId>) {
        let heights = self.row_heights();
        let reads = (host.and_then(|id| self.tiled_window_index(id))).filter(|&index| {
            let selections = &self.windows[index].selections;
            let placed = selections.mark_active().is_active() || selections.len() > 1;
            !placed && !self.at_native_end(index) && !self.cursors_stay(index)
        });
        let top = reads.map(|index| {
            let window = &self.windows[index];
            window.top_px(&self.shown(window).drawn(), heights)
        });
        self.lay_out(self.frame.size());
        if let Some((index, top)) = reads.zip(top) {
            self.above_float(index, |editor| {
                let (window, buffer) = editor.window_mut(index);
                let display = buffer.drawn();
                window.set_top_px(top, &display, heights);
                window.realize_view(&display);
            });
        }
    }

    /// Scrolls the view of the window at `index` by `rows`, as the wheel does, its cursors
    /// staying where they are if `cursors_stay`. Returns whether it moved.
    fn wheel_view(&mut self, index: usize, rows: isize, cursors_stay: bool) -> bool {
        let heights = self.row_heights();
        let names = self.names_of(index);
        let (window, buffer) = self.window_mut(index);
        let display = buffer.drawn();
        let before = (window.scroll(), window.vscroll());
        // The rows the wheel reaches, wrapped first if provisional (ADR 0103).
        realize_lines(window, &display, rows);
        if window.rows(&display).has_tall_rows() {
            let next = window
                .px_rows(&display, heights)
                .wheel(window.top_px(&display, heights), rows);
            match cursors_stay {
                true => window.set_view_px(next, &display),
                false => window.set_top_px(next, &display, heights),
            };
        } else {
            let top = window.top_row(&display);
            let next = window::wheel(top, window.size(), window.row_count(&display), rows);
            let next = past_names(names, top, next);
            if cursors_stay {
                let left = before.0.left;
                window.set_view_top(ViewTop { row: next, left }, &display);
            } else {
                window.set_top(next, &display);
            }
        }
        window.realize_view(&display);
        (window.scroll(), window.vscroll()) != before
    }

    /// Whether the wheel leaves the cursors of the tiled window at `index` where they are, out
    /// of view too: beneath a preedit or a prompt (ADR 0069, ADR 0072). The window beneath the
    /// prompts is the selected one while none is open.
    pub(in crate::editor) fn cursors_stay(&self, index: usize) -> bool {
        index == self.tiled_index() && (self.preedit.is_some() || !self.prompts.is_empty())
    }

    /// Scrolls the selected window by a screen, its height less 2 rows of context, toward the
    /// end if `forward` (`C-v`) and else toward the start (`M-v`), and moves cursors that would
    /// leave it to the start of its nearest row (ADR 0040). Where its rows have blocks among
    /// them, the screen is in pixels, and goes into a block taller than the window by
    /// `vscroll` (ADR 0246). Returns whether the view moved.
    ///
    /// # Errors
    ///
    /// The edge it cannot scroll past, with nothing moved.
    pub fn scroll_screen(&mut self, forward: bool) -> Result<bool, Edge> {
        self.scroll_screen_at(self.selected, forward)
    }

    /// [`Editor::scroll_screen`] for the tiled window `id`, selected or not, as
    /// `scroll-other-window` scrolls the next one (ADR 0190). Returns whether the view moved:
    /// never for a window that is not tiled.
    ///
    /// # Errors
    ///
    /// The edge it cannot scroll past, with nothing moved.
    pub fn scroll_screen_of(&mut self, id: WindowId, forward: bool) -> Result<bool, Edge> {
        let Some(index) = self.tiled_window_index(id) else {
            return Ok(false);
        };
        self.in_other_window(index, |editor| editor.scroll_screen_at(index, forward))
    }

    fn scroll_screen_at(&mut self, index: usize, forward: bool) -> Result<bool, Edge> {
        // A screen is the rows the person sees, above the composer's float (ADR 0308, as
        // amended).
        let size = self.above_float(index, |editor| editor.windows[index].size());
        let rows = size.rows;
        if self.has_tall_rows(index) {
            let lines = isize::try_from(rows).unwrap_or(isize::MAX);
            let lines = if forward { lines } else { -lines };
            return self.scroll_px_at(index, lines, |px, at| px.screen(at, forward));
        }
        let lines = window::screen_lines(size);
        let lines = isize::try_from(lines).unwrap_or(isize::MAX);
        self.scroll_lines_at(index, if forward { lines } else { -lines })
    }

    /// Scrolls the selected window by `lines` view rows, the text up, toward the end, if
    /// positive, as Emacs's `scroll-up` does, and moves cursors that would leave it to the
    /// start of its nearest row (ADR 0040). The rows it reaches are wrapped first if they are
    /// provisional (ADR 0103). Rows of blocks count as the screen counts them, each its own
    /// height (ADR 0246). Returns whether the view moved.
    ///
    /// # Errors
    ///
    /// The edge it cannot scroll past, with nothing moved.
    pub fn scroll_lines(&mut self, lines: isize) -> Result<bool, Edge> {
        self.scroll_lines_at(self.selected, lines)
    }

    /// [`Editor::scroll_lines`] for the tiled window `id`, selected or not, as
    /// `scroll-other-window` scrolls the next one (ADR 0190). Returns whether the view moved:
    /// never for a window that is not tiled.
    ///
    /// # Errors
    ///
    /// The edge it cannot scroll past, with nothing moved.
    pub fn scroll_lines_of(&mut self, id: WindowId, lines: isize) -> Result<bool, Edge> {
        let Some(index) = self.tiled_window_index(id) else {
            return Ok(false);
        };
        self.in_other_window(index, |editor| editor.scroll_lines_at(index, lines))
    }

    pub(in crate::editor) fn scroll_lines_at(
        &mut self,
        index: usize,
        lines: isize,
    ) -> Result<bool, Edge> {
        if self.has_tall_rows(index) {
            return self.scroll_px_at(index, lines, |px, at| px.lines(at, lines));
        }
        // Cursors it leaves go to the rows above the composer's float (ADR 0308, as amended).
        let moved = self.above_float(index, |editor| {
            let names = editor.names_of(index);
            let (window, buffer) = editor.window_mut(index);
            let display = buffer.drawn();
            realize_lines(window, &display, lines);
            let (top, row_count) = (window.top_row(&display), window.row_count(&display));
            let count = lines.unsigned_abs();
            let next = if lines >= 0 {
                window::scroll_up(top, row_count, count)
            } else {
                window::scroll_down(top, count)
            }?;
            let moved = window.set_top(past_names(names, top, next), &display);
            window.realize_view(&display);
            Ok::<bool, Edge>(moved)
        })?;
        if moved && lines > 0 {
            self.reach_native_end(index);
        }
        Ok(moved)
    }

    /// Scrolls the window at `index`, whose rows have blocks among them, to the top `step` gives
    /// from its own, after wrapping the rows `lines` reaches, and moves the cursors the view
    /// leaves behind (ADR 0246).
    fn scroll_px_at(
        &mut self,
        index: usize,
        lines: isize,
        step: impl FnOnce(&PxRows<'_>, TopPx) -> Result<TopPx, Edge>,
    ) -> Result<bool, Edge> {
        let heights = self.row_heights();
        // Cursors it leaves go to the rows above the composer's float (ADR 0308, as amended).
        let moved = self.above_float(index, |editor| {
            let (window, buffer) = editor.window_mut(index);
            let display = buffer.drawn();
            realize_lines(window, &display, lines);
            let at = window.top_px(&display, heights);
            let next = step(&window.px_rows(&display, heights), at)?;
            let moved = window.set_top_px(next, &display, heights);
            window.realize_view(&display);
            Ok::<bool, Edge>(moved)
        })?;
        if moved && lines > 0 {
            self.reach_native_end(index);
        }
        Ok(moved)
    }

    /// Whether the rows of the window at `index` are of more than one height, a block's or a
    /// scaled line's among them, so that it scrolls by pixels (ADR 0246).
    pub(in crate::editor) fn has_tall_rows(&self, index: usize) -> bool {
        let window = &self.windows[index];
        window.rows(&self.shown(window).drawn()).has_tall_rows()
    }

    /// Scrolls the selected window so that its primary cursor's view row is where `target`
    /// says, as `C-l` does (ADR 0058). Returns whether the view moved.
    pub fn recenter(&mut self, target: Recenter) -> bool {
        self.recenter_at(self.selected, target)
    }

    /// [`Editor::recenter`] for the tiled window `id`, selected or not, as
    /// `recenter-other-window` recenters the next one (ADR 0190). Returns whether the view
    /// moved: never for a window that is not tiled.
    pub fn recenter_of(&mut self, id: WindowId, target: Recenter) -> bool {
        let Some(index) = self.tiled_window_index(id) else {
            return false;
        };
        self.in_other_window(index, |editor| editor.recenter_at(index, target))
    }

    /// Follows the selected window's primary cursor after the host moved it to a place, as a
    /// jump does (ADR 0317): `fresh` says the jump put in the window a buffer it did not show
    /// before. Returns whether the view moved.
    pub fn follow_jump(&mut self, fresh: bool) -> bool {
        self.follow_jump_at(self.selected, fresh)
    }

    /// Follows the primary cursor of the window at `index` after a jump to a place (ADR 0317):
    /// as little as shows it when it is in view, else, or when `fresh`, with its row in the
    /// middle of the window, as far as the first row lets it. Sideways it follows as ever.
    pub(in crate::editor) fn follow_jump_at(&mut self, index: usize, fresh: bool) -> bool {
        let vertical = |window: &Window| (window.scroll().start, window.vscroll());
        let before = vertical(&self.windows[index]);
        let followed = self.follow_window(index);
        if !fresh && vertical(&self.windows[index]) == before {
            return followed;
        }
        let centered = self.recenter_at(index, Recenter::Middle);
        followed | centered
    }

    fn recenter_at(&mut self, index: usize, target: Recenter) -> bool {
        let heights = self.row_heights();
        let (window, buffer) = self.window_mut(index);
        let display = buffer.drawn();
        let cursor = window.selections.primary().cursor;
        window.realize(&display, cursor, window.size().rows);
        let row = window.cursor_row(&display);
        let moved = if window.rows(&display).has_tall_rows() {
            let top = window.px_rows(&display, heights).recenter(row, target);
            window.set_top_px(top, &display, heights)
        } else {
            let top = window::recenter_top(row, window.size(), target);
            window.set_top(top, &display)
        };
        window.realize_view(&display);
        moved
    }

    /// Runs `scroll` on the window at `index`, which spends what is left of the command's wrap
    /// budget, its wrap first in step with its buffer, and gives the rest back to the selected
    /// window (ADR 0112).
    pub(in crate::editor) fn in_other_window<R>(
        &mut self,
        index: usize,
        scroll: impl FnOnce(&mut Self) -> R,
    ) -> R {
        if index == self.selected {
            return scroll(self);
        }
        self.sync_wrap(index);
        self.pass_wrap_budget(index);
        let result = scroll(self);
        self.pass_wrap_budget(self.selected);
        result
    }
}

/// Wraps the rows scrolling `window` by `lines` reaches, toward the end if positive, if they
/// are provisional (ADR 0103).
fn realize_lines(window: &mut Window, display: &DisplaySnapshot, lines: isize) {
    let count = lines.unsigned_abs();
    if lines >= 0 {
        let reach = window.size().rows.saturating_add(count);
        window.realize(display, window.scroll().start, reach);
    } else {
        // The rows just above the top first, from an anchor before it, so that a provisional
        // row there does not take the top to its line's start.
        window.realize(display, window.scroll().start.saturating_sub(1), 0);
        let row = window.top_row(display).saturating_sub(count);
        let at = window.rows(display).start(row);
        window.realize(display, at, count);
    }
}

/// Scrolls `window`, whose rows have blocks among them, by the fewest pixels that show its
/// primary cursor's row, `row` (ADR 0246), and drops a `vscroll` that no longer shows, as after
/// a resize that made its unit fit.
pub(in crate::editor) fn follow_px(
    window: &mut Window,
    display: &DisplaySnapshot,
    heights: RowHeights,
    row: usize,
) {
    let at = window.top_px(display, heights);
    let next = window
        .px_rows(display, heights)
        .follow(at, row)
        .unwrap_or(at);
    window.set_view_px(next, display);
}

#[cfg(test)]
#[path = "scroll_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "jump_landing_tests.rs"]
mod jump_landing_tests;
