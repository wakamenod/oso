//! The completion popup and the description at point under the mouse (ADR 0269, step 2). A
//! left press on a popup's row inserts that row, as Corfu's click does; any other press over
//! the popup or the description does nothing, and each stays. A press or a wheel turn elsewhere
//! inserts the popup's previewed row first, as a key not the popup's own does (ADR 0238), and
//! closes it; the press then acts beneath, which closes the description (`mouse_pressed`).
//!
//! Must not depend on: how a frame is drawn, beyond where the two floats are.

use oso_core::frame::{FloatRegions, PixelGrid};
use oso_core::window::Screen;
use oso_platform::window::{MouseButton, Position};

use super::super::super::App;
use crate::app::cards::float_grid;
use crate::app::input::over_shifted;

impl App {
    /// A press of `button` at `at`, while the completion popup or the description at point
    /// shows: whether it was over one of them, which took it. A press elsewhere commits the
    /// popup's preview and closes it, and is not taken.
    pub(super) fn popup_pressed(&mut self, button: MouseButton, at: Position) -> bool {
        if self.editor.completion_popup().is_some() {
            let Some((regions, (row, column))) = self.over_popup(at) else {
                self.mouse_left_popup();
                return false;
            };
            self.end_drag();
            let text = regions.inner;
            let on_row = (text.row..text.row + text.rows).contains(&row)
                && (text.column..text.column + text.columns).contains(&column);
            if button == MouseButton::Left && on_row {
                if let Err(Some(error)) = self.editor.completion_popup_click(row - text.row) {
                    self.editor.message(error.to_string());
                }
                self.editor.note_persons_command();
                self.request_redraw();
            }
            return true;
        }
        let hover = self.editor.hover_layout();
        if self
            .grid()
            .is_some_and(|grid| over_shifted(hover, float_grid(&self.editor, grid), Some(at)))
        {
            self.end_drag();
            return true;
        }
        false
    }

    /// The wheel turned `rows` at `at`, `turns` if it moved at all, while the completion popup
    /// may show: over it, it scrolls its rows, and says whether they moved; elsewhere a turn
    /// puts its preview in and closes it, and `None` lets the wheel go on beneath.
    pub(in crate::app) fn wheel_popup(
        &mut self,
        rows: isize,
        at: Option<Position>,
        turns: bool,
    ) -> Option<bool> {
        self.editor.completion_popup()?;
        if at.is_none_or(|at| self.over_popup(at).is_none()) {
            if turns {
                self.mouse_left_popup();
            }
            return None;
        }
        let moved = rows != 0 && self.editor.scroll_completion_popup(rows);
        if moved {
            self.request_redraw();
        }
        Some(moved)
    }

    /// The mouse acted away from the completion popup, while one is open: its previewed row
    /// goes in, as for a key not the popup's own (ADR 0238), and it closes.
    pub(in crate::app) fn mouse_left_popup(&mut self) {
        if self.editor.completion_popup().is_none() {
            return;
        }
        self.editor.commit_completion_preview();
        self.editor.close_completion_popup();
        self.request_redraw();
    }

    /// The completion popup's regions and the cell under `at` on its grid, which is its shift
    /// below the frame's (ADR 0246), while it shows and `at` is over it.
    fn over_popup(&self, at: Position) -> Option<(FloatRegions, (usize, usize))> {
        let mut screen = Screen::default();
        self.editor.screen(&mut screen);
        let regions = self.editor.completion_popup_regions(&screen)?;
        let cell = shifted_cell(regions, float_grid(&self.editor, self.grid()?), at)?;
        crate::app::input::over(Some(regions), Some(cell)).then_some((regions, cell))
    }
}

/// The cell under `at` on the grid of a float at point, `regions`' shift below the frame's.
fn shifted_cell(regions: FloatRegions, grid: PixelGrid, at: Position) -> Option<(usize, usize)> {
    // Less than a cell, so whole in an `f32`.
    #[expect(clippy::cast_precision_loss, reason = "less than a cell")]
    let shift = regions.shift as f32;
    grid.moved(shift).cell_at(at.x, at.y)
}
