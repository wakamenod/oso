//! Where a native session's request takes its answer, and point kept there as the session's next
//! request shows in the place of one the person answered (ADR 0182, "Several requests").
//!
//! Must not depend on: key presses or how a frame is drawn; the host says when a request went and
//! when the next one shows.
//!
//! - A call takes its answer on its line; a call's questions in their float, which `C-c C-j` on
//!   their line opens (ADR 0310).
//! - Point at the line or the questions' float of a request the person answered is at the next
//!   one's line, which waited behind it: the person is answering. A float never opens by itself.
//!   Not after a space's orchestrator answered, nor after a request went otherwise.

use oso_core::window::DockSlot;

use crate::app::App;
use crate::app::sessions::hosting::native::carrier::carrier;
use crate::sessions::worker::SessionKey;

impl App {
    /// Point goes to session `key`'s line, if its window has room for it: a call's answer is given
    /// there, and its questions' float is opened from there. Whether it went.
    pub(in crate::app::sessions::hosting::native::permissions) fn select_line(
        &mut self,
        key: SessionKey,
    ) -> bool {
        let Some(native) = self.hosting.natives.map.get(&key) else {
            return false;
        };
        let shown = carrier(&self.editor, native.buffer, DockSlot::Request);
        let line = shown.and(self.editor.dock_window(native.buffer, DockSlot::Request));
        let Some(line) = line else {
            return false;
        };
        self.editor.select_window(line);
        true
    }

    /// As session `key`'s request shows in the place of one that was answered, point that was at
    /// that one's line or questions' float is at this one's line, the person answering (ADR 0182, "Several
    /// requests"). Whether it was kept.
    pub(super) fn point_kept(&mut self, key: SessionKey) -> bool {
        let requests = &mut self.hosting.natives.permissions.requests;
        if requests.kept.take_if(|kept| *kept == key).is_none() {
            return false;
        }
        if !self.select_line(key) {
            return false;
        }
        self.point_moved_by_oso();
        self.came_to_request();
        self.request_redraw();
        true
    }

    /// The requests that were to show did: point kept for none of them is kept for no later one.
    pub(in crate::app::sessions::hosting::native::permissions) fn point_kept_for_none(&mut self) {
        self.hosting.natives.permissions.requests.kept = None;
    }
}
