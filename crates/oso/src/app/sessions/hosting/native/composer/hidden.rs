//! A composer the person hid (ADR 0308, Q5, Q6): `C-u C-c C-o` hides its float and keeps its
//! text, and a click on its draft's pill brings it back, as `i` in its transcript does.
//!
//! Must not depend on: how a frame is drawn: the pill's place is the drawing's to say.

use oso_core::window::DockSlot;
use oso_platform::window::Position;

use crate::app::App;
use crate::app::draw::pill_at;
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
}
