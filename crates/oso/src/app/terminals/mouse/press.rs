//! A left press on a text buffer's text: point goes to the cell under it (ADR 0183), or, on a
//! picture of a grid of a native session's transcript, to the picture, which opens (ADR 0325).
//! Either selects the window, as the person's command there.
//!
//! Must not depend on: how a frame is drawn, beyond where a window's text and rows are.

use oso_core::window::WindowId;
use oso_platform::window::Position;

use super::super::super::App;
use super::place::text_place;
use crate::app::cards::text_grid;

impl App {
    /// A left press at `at` on the text of `window`, a text buffer's: selects the window, and
    /// moves point to the cell under it as a plain motion (ADR 0183), on the row whose pixels
    /// hold it (ADR 0246).
    pub(super) fn press_point(&mut self, window: WindowId, at: Position) {
        // Read from the rows drawn now, before selecting lays the frame out again.
        let inside = self.place_in_text(window, at);
        let moved = inside.is_some_and(|(y, x)| self.editor.click_point(window, y, x));
        self.select_pressed(window, moved);
    }

    /// The pixel of the text of the tiled window `window` under `at`, its row's `y` and `x` from
    /// the text's top left, if it is on the text.
    pub(in crate::app) fn place_in_text(
        &self,
        window: WindowId,
        at: Position,
    ) -> Option<(u32, u32)> {
        let grid = self.view.as_ref()?.render_state.pixel_grid();
        let text = self.editor.frame().regions(window)?.text;
        let grid = text_grid(&self.editor, grid, (window, text));
        text_place(grid, text, at)
    }

    /// Selects the window `window` a press was on the text of, which `moved` its point, or not.
    fn select_pressed(&mut self, window: WindowId, moved: bool) {
        let selected = window == self.editor.tiled().0.id();
        if !selected {
            self.editor.select_window(window);
            self.start_released();
            if moved {
                // So that the other window of a review's pair follows, as after a key.
                self.editor.follow_cursor();
            }
        }
        // A click into a window counts as the person's command there (ADR 0118, Q9).
        self.editor.note_persons_command();
        self.request_redraw();
    }

    /// A left press at `at` on a picture of a grid of a native session's transcript in `window`
    /// (ADR 0325): selects the window, puts the picture at point and opens it. Whether it was on
    /// one.
    pub(super) fn picture_pressed(&mut self, window: WindowId, at: Position) -> bool {
        let Some(line) = (self.place_in_text(window, at))
            .and_then(|(y, x)| self.editor.press_picture(window, y, x))
        else {
            return false;
        };
        self.select_pressed(window, true);
        let buffer = self.editor.tiled().0.buffer();
        self.open_pressed_picture(buffer, line);
        true
    }
}
