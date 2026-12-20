//! A composer the person hid (ADR 0308, Q5, Q6): `C-u C-c C-o` hides its float and keeps its
//! text, and a click on its draft's pill brings it back, as `i` in its transcript does. And the
//! mark of rows below a transcript's view, over the composer's float: a click on it scrolls the
//! window to its end (ADR 0308, as amended).
//!
//! Must not depend on: how a frame is drawn: the pill's and the mark's places are the drawing's
//! to say.

use oso_core::editor::Editor;
use oso_core::window::{DockSlot, WindowId};
use oso_platform::window::Position;

use crate::app::App;
use crate::app::draw::{below_at, pill_at};
use crate::sessions::worker::SessionKey;

impl App {
    /// `C-u C-c C-o`: back to native session `key`'s transcript, its composer's float hidden and
    /// its text kept, until `i` or `C-c C-o` there (ADR 0308, Q5).
    pub(super) fn composer_hide(&mut self, key: SessionKey) {
        if let Some(native) = self.hosting.natives.map.get(&key) {
            (self.editor).set_dock_hidden(native.buffer, DockSlot::Composer, true);
        }
        self.composer_go(key, false);
    }

    /// A press at `at`: on a hidden composer's pill, brings the composer back, its window
    /// selected. Whether it was on one.
    pub(in crate::app) fn pill_pressed(&mut self, at: Position) -> bool {
        let Some(view) = self.view.as_ref() else {
            return false;
        };
        let grid = view.render_state.pixel_grid();
        let Some((row, column)) = self.editor.frame().cell_at(grid, at.x, at.y) else {
            return false;
        };
        let natives = &self.hosting.natives;
        let Some(host) = pill_at(&self.editor, Some(natives), row, column) else {
            return false;
        };
        let key =
            (natives.map.iter()).find_map(|(key, native)| (native.buffer == host).then_some(*key));
        if let Some(key) = key {
            self.composer_go(key, true);
            self.editor.note_persons_command();
            self.request_redraw();
        }
        true
    }

    /// A press at `at`: on the mark of rows below a transcript's view, scrolls that window to
    /// its end, as the wheel does, so that it follows the end again; it is not selected. Whether
    /// it was on one.
    pub(in crate::app) fn below_pressed(&mut self, at: Position) -> bool {
        let Some(view) = self.view.as_ref() else {
            return false;
        };
        let grid = view.render_state.pixel_grid();
        let Some((row, column)) = self.editor.frame().cell_at(grid, at.x, at.y) else {
            return false;
        };
        let natives = Some(&self.hosting.natives);
        let Some((window, rows)) = below_at(&self.editor, natives, row, column) else {
            return false;
        };
        to_end(&mut self.editor, window, rows);
        self.editor.note_persons_command();
        self.request_redraw();
        true
    }
}

/// Scrolls `window`, with `rows` below its view, to its end.
fn to_end(editor: &mut Editor, window: WindowId, rows: usize) {
    // Past the rows below, with a screen more for rows a wrap has yet to lay out.
    let screen = (editor.regions(window)).map_or(0, |regions| regions.text.rows);
    let rows = isize::try_from(rows + screen).unwrap_or(isize::MAX);
    editor.scroll_view(window, rows);
}

#[cfg(test)]
mod tests;
