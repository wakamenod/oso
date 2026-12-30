//! A composer the person hid (ADR 0308, Q5, Q6, and as amended): `C-g` and `C-u C-c C-o` hide its
//! float and keep its text, and a click on its draft's pill brings it back, as `a` and `i` in its
//! transcript do. What goes by itself never does ([`App::composer_back`]), but for a message that
//! comes back to it ([`App::composer_returns`]). And the
//! mark of rows below a transcript's view, over the composer's float: a click on it scrolls the
//! window to its end (ADR 0308, as amended).
//!
//! Must not depend on: how a frame is drawn: the pill's and the mark's places are the drawing's
//! to say.

use oso_core::buffer::{BufferId, Mode};
use oso_core::editor::Editor;
use oso_core::window::{DockSlot, Window, WindowId};
use oso_platform::window::Position;

use crate::app::App;
use crate::app::draw::{below_at, pill_at};
use crate::sessions::worker::SessionKey;

impl App {
    /// `C-g` and `C-u C-c C-o`: back to native session `key`'s transcript, its composer's float hidden and
    /// its text kept, until `a` or `i` there (ADR 0308, Q5).
    pub(super) fn composer_hide(&mut self, key: SessionKey) {
        if let Some(native) = self.hosting.natives.map.get(&key) {
            (self.editor).set_dock_hidden(native.buffer, DockSlot::Composer, true);
        }
        self.composer_go(key, false);
    }

    /// Point leaves what was docked in native session `key`'s transcript, or shown in its place, and
    /// is gone: to its composer, or to the transcript if the person hid that. What goes may go by an
    /// agent's doing, so it never shows a composer again (ADR 0308, as amended).
    pub(in crate::app::sessions::hosting::native) fn composer_back(&mut self, key: SessionKey) {
        let Some(native) = self.hosting.natives.map.get(&key) else {
            return;
        };
        let transcript = native.buffer;
        if !self.editor.dock_hidden(transcript, DockSlot::Composer) {
            return self.composer_go(key, true);
        }
        if self.editor.tiled().0.buffer() == transcript {
            return;
        }
        // Not where it is shown nowhere: nothing is opened for what went.
        let window = (self.editor.windows())
            .find(|window| window.buffer() == transcript)
            .map(Window::id);
        if let Some(window) = window {
            self.editor.select_window(window);
        }
    }

    /// The buffer of the window the person is in: of a docked one, the transcript it is docked in.
    pub(in crate::app) fn person_in(&self) -> BufferId {
        let (window, _) = self.editor.tiled();
        window.docked().map_or(window.buffer(), |(host, _)| host)
    }

    /// The person came to the session whose transcript is `transcript`, which is selected, from the
    /// buffer `from` ([`App::person_in`]): to its composer, if they come in there
    /// ([`Editor::way_in`]). One who was in it already stays where they are.
    pub(in crate::app) fn come_into_composer(&mut self, from: BufferId, transcript: BufferId) {
        let (window, _) = self.editor.tiled();
        if from == transcript || window.buffer() != transcript {
            return;
        }
        // No agent's command reaches this. One opened to agents later must carry who asked, as
        // `runs_for_agent` is false again by the time its request is carried out.
        self.editor.select_window(self.editor.way_in(window.id()));
    }

    /// A message of the person's that was not taken is in native session `key`'s composer again:
    /// it shows, if they hid it, and point stays. Not while a request waits in the session, whose
    /// rows it would cover as they are read: the draft's pill alone says it then.
    pub(in crate::app::sessions::hosting::native) fn composer_returns(&mut self, key: SessionKey) {
        if self.native_asks_person(key) {
            return;
        }
        if let Some(native) = self.hosting.natives.map.get(&key) {
            (self.editor).set_dock_hidden(native.buffer, DockSlot::Composer, false);
        }
    }

    /// A dictation asked for in a native session's transcript, which takes no text, is for its
    /// composer: that shows and is selected. Whether there is a place to dictate into; if not, it
    /// was said why.
    pub(in crate::app) fn dictates_into_composer(&mut self) -> bool {
        let (window, buffer) = self.editor.current();
        if !buffer.is_native_session() {
            return true;
        }
        let Some(key) = self.native_shown_in(window) else {
            return true;
        };
        self.composer_go(key, true);
        self.editor.current().1.mode() == Mode::Composer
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
