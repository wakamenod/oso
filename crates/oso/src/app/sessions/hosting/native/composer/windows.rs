//! The window that carries a native session's composer: which one it is, its transcript put at its
//! end, and the person's going to the composer and back.
//!
//! Must not depend on: key presses, what the composer holds or how a frame is drawn.

use oso_core::buffer::BufferId;
use oso_core::window::{DockSlot, WindowId};

use super::HIDDEN;
use crate::app::App;
use crate::app::sessions::hosting::native::carrier::carrier;
use crate::sessions::worker::SessionKey;

impl App {
    /// Puts the window that carries native session `key`'s composer at the end of its
    /// transcript, with its mark, so that it follows the conversation.
    pub(super) fn transcript_to_end(&mut self, key: SessionKey) {
        let Some(transcript) = self.hosting.natives.map.get(&key).map(|n| n.buffer) else {
            return;
        };
        let end = (self.editor.buffer(transcript)).map(|buffer| buffer.text().len());
        let carrier = self.transcript_carrier(key, transcript);
        let window = carrier.and_then(|id| self.editor.window_by_id(id));
        if let (Some(end), Some(window)) = (end, window) {
            let mut selections = window.selections.clone();
            selections.keep_primary();
            selections.move_primary(end);
            let (id, scroll) = (window.id(), window.scroll());
            self.editor.restore_positions_in(id, selections, scroll);
        }
    }

    /// The window that carries native session `key`'s composer, which shows `transcript`. With the
    /// composer hidden, the selected window, if it shows it.
    fn transcript_carrier(&mut self, key: SessionKey, transcript: BufferId) -> Option<WindowId> {
        self.composer(key);
        // As its request's line has its place, that window is the one (ADR 0182).
        let carried = [DockSlot::Composer, DockSlot::Request]
            .into_iter()
            .find_map(|slot| carrier(&self.editor, transcript, slot))
            .map(|(id, _)| id);
        carried.or_else(|| {
            let (selected, _) = self.editor.tiled();
            (selected.buffer() == transcript).then(|| selected.id())
        })
    }

    /// `a`, `i` and `C-c C-o`: to the composer, or back to the window that carries it.
    pub(in crate::app::sessions::hosting::native) fn composer_go(
        &mut self,
        key: SessionKey,
        to_composer: bool,
    ) {
        let Some(transcript) = self
            .hosting
            .natives
            .map
            .get(&key)
            .map(|native| native.buffer)
        else {
            return;
        };
        // Hidden by the person, it shows again (ADR 0308, Q5).
        if to_composer {
            (self.editor).set_dock_hidden(transcript, DockSlot::Composer, false);
        }
        // A request's line is never out of sight for it (ADR 0182).
        let line = carrier(&self.editor, transcript, DockSlot::Request).is_some();
        if to_composer && line && carrier(&self.editor, transcript, DockSlot::Composer).is_none() {
            return self.editor.message(HIDDEN);
        }
        let composer = self.composer(key);
        let docked = composer.and(self.editor.dock_window(transcript, DockSlot::Composer));
        let shown = docked.and_then(|id| Some((id, self.editor.regions(id)?.text)));
        if to_composer {
            return match shown {
                Some((id, _)) => self.editor.select_window(id),
                None => self.editor.message(HIDDEN),
            };
        }
        match self.transcript_carrier(key, transcript) {
            Some(id) => self.editor.select_window(id),
            None => self.editor.show(transcript),
        }
    }
}
