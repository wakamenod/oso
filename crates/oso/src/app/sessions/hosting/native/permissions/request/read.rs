//! What of a native session's call the person was shown (ADR 0182, "Reading"): what the window that
//! carries its line shows of its block, looked at after each event, as each frame was presented,
//! and before a key answers.
//!
//! Must not depend on: key presses. What is read of it is the reading's own to say.
//!
//! - Only of the window the session's line is laid out in, and of its rows the composer's float
//!   leaves in view (ADR 0308), and only while it, or what is docked in it, is selected, oso's
//!   window is in front and in sight, and nothing is open over the rows: a prompt, a menu, a
//!   float, a jump's labels, or an input method's candidates.
//! - A frame's view is taken as the frame was built, before it was drawn: what came after is another.
//! - Rows are laid out only while the request may be read: else a look costs a few seeks.

use std::time::Instant;

use oso_core::display_map::wrap_map::WrapSnapshot;
use oso_core::editor::Editor;
use oso_core::window::{DockSlot, Screen};

use crate::app::App;
use crate::app::sessions::hosting::native::NativeSessions;
use crate::app::sessions::hosting::native::carrier::carrier;
use crate::sessions::native::request::reading::View;
use crate::sessions::native::request::reading::rows::rows;
use crate::sessions::native::tail::Part;
use crate::sessions::worker::SessionKey;

/// Room for what a window shows, kept between looks.
#[derive(Default)]
pub(super) struct Room {
    screen: Screen,
    view: View,
    /// What each shown call's window shows as the frame under way was built, the first `framed`.
    frame: Vec<(SessionKey, View)>,
    framed: usize,
}

impl std::fmt::Debug for Room {
    /// Leaves out the rows, as a screen's does.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Room").finish_non_exhaustive()
    }
}

/// Puts what the window that carries session `key`'s line shows of its block in `view`: attended
/// only if `watched`, which says that nothing is open over it and the person is at it.
pub(super) fn view_of(
    editor: &Editor,
    natives: &NativeSessions,
    (key, watched): (SessionKey, bool),
    (screen, view): (&mut Screen, &mut View),
) {
    view.rows.clear();
    (view.window, view.columns) = (None, 0);
    (view.wraps, view.attended) = (false, false);
    let Some(native) = natives.map.get(&key) else {
        return;
    };
    let Some((id, regions)) = carrier(editor, native.buffer, DockSlot::Card) else {
        return;
    };
    view.window = Some(id);
    // The window, or one docked in it, which is laid out in the one window that carries them.
    let (selected, _) = editor.tiled();
    let here = selected.id() == id
        || selected
            .docked()
            .is_some_and(|(host, _)| host == native.buffer);
    view.attended = watched && here;
    if !view.attended {
        return;
    }
    let (Some(window), Some(buffer)) = (editor.window_by_id(id), editor.buffer(native.buffer))
    else {
        return;
    };
    let display = buffer.display();
    editor.screen_of(id, screen);
    view.columns = regions.text.columns;
    // What is laid out, and not what the buffer asks for: a narrow window does not wrap.
    let wraps = (window.wrap_of(&display)).is_some_and(WrapSnapshot::wraps);
    view.wraps = wraps && window.scroll().left == 0;
    let body = native.part_place(Part::Body);
    rows(
        screen,
        &display,
        (
            uncovered(editor, native.buffer, regions),
            editor.frame().cell_height(),
        ),
        &body,
        &mut view.rows,
    );
}

/// The rows of `regions`' text that the composer's float docked under `transcript` leaves in view,
/// from its top: those above it, as it covers the rest (ADR 0308).
fn uncovered(
    editor: &Editor,
    transcript: oso_core::buffer::BufferId,
    regions: &oso_core::frame::WindowRegions,
) -> usize {
    let composer = editor.dock_window(transcript, DockSlot::Composer);
    let float = composer.and_then(|id| editor.frame().floated(id));
    let text = regions.text;
    float
        .filter(|float| (text.row..text.row + text.rows).contains(&float.row))
        .map_or(text.rows, |float| float.row - text.row)
}

impl App {
    /// Whether the person is at oso's window with nothing open over its rows, as a row read then
    /// was seen.
    fn rows_are_seen(&self) -> bool {
        let editor = &self.editor;
        self.window_seen_since().is_some()
            && editor.prompt().is_none()
            && !self.dispatcher.menu_open()
            && editor.hover().is_none()
            && editor.completion_popup().is_none()
            && editor.jump().is_none()
            && !self.composing()
    }

    /// Looks at what session `key`'s call's window shows, at `now`.
    pub(super) fn look_at_request(&mut self, key: SessionKey, now: Instant) {
        let watched = self.rows_are_seen();
        let mut room = std::mem::take(&mut self.hosting.natives.permissions.requests.room);
        view_of(
            &self.editor,
            &self.hosting.natives,
            (key, watched),
            (&mut room.screen, &mut room.view),
        );
        self.looked(key, &room.view, false, now);
        self.hosting.natives.permissions.requests.room = room;
    }

    /// What session `key`'s call's window showed at `now` was `view`, a frame of it `presented` or
    /// not.
    fn looked(&mut self, key: SessionKey, view: &View, presented: bool, now: Instant) {
        let permissions = &mut self.hosting.natives.permissions;
        let Some(request) = (permissions.asks.shown_mut(key)).and_then(|ask| ask.request_mut())
        else {
            return;
        };
        if !request.reading.look(view, presented, now) {
            return;
        }
        // What the line says of it may be another thing now; a question's choices say nothing of it.
        if let Some(waiting) = permissions.requests.waiting(key) {
            waiting.drawn.stale = true;
        }
        // It is read once a frame of it was presented.
        if view.attended && !presented {
            self.request_redraw();
        }
    }

    /// A frame is about to be drawn: what it shows of each shown call is kept.
    pub(in crate::app) fn note_frame_of_requests(&mut self) {
        let requests = &mut self.hosting.natives.permissions.requests;
        requests.room.framed = 0;
        if requests.waiting.is_empty() {
            return;
        }
        let mut room = std::mem::take(&mut requests.room);
        let watched = self.rows_are_seen();
        for waiting in &self.hosting.natives.permissions.requests.waiting {
            if room.framed == room.frame.len() {
                room.frame.push((waiting.key, View::default()));
            }
            let (key, view) = &mut room.frame[room.framed];
            *key = waiting.key;
            let into = (&mut room.screen, view);
            view_of(
                &self.editor,
                &self.hosting.natives,
                (waiting.key, watched),
                into,
            );
            room.framed += 1;
        }
        self.hosting.natives.permissions.requests.room = room;
    }

    /// The frame was drawn, and `presented` or not: what it showed was seen from now on.
    pub(in crate::app) fn frame_of_requests_drawn(&mut self, presented: bool) {
        let requests = &mut self.hosting.natives.permissions.requests;
        if requests.room.framed == 0 {
            return;
        }
        requests.drawn_now = true;
        let room = std::mem::take(&mut requests.room);
        for (key, view) in room.frame.iter().take(room.framed) {
            self.looked(*key, view, presented, Instant::now());
            self.draw_line(*key);
        }
        self.hosting.natives.permissions.requests.room = room;
    }

    /// When what is in view of a call is read, if nothing changes first.
    pub(in crate::app::sessions::hosting::native) fn request_read_deadline(
        &self,
    ) -> Option<Instant> {
        let permissions = &self.hosting.natives.permissions;
        (permissions.requests.waiting.iter())
            .filter_map(|waiting| {
                permissions
                    .asks
                    .shown(waiting.key)?
                    .request()?
                    .reading
                    .due()
            })
            .min()
    }
}

#[cfg(test)]
#[path = "read_tests.rs"]
mod tests;
