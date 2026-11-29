//! Where a native session's request takes its answer, and point kept there as the session's next
//! request shows in the place of one the person answered (ADR 0182, "Several requests").
//!
//! Must not depend on: key presses or how a frame is drawn; the host says when a request went and
//! when the next one shows.
//!
//! - A call takes its answer on its line, a question in its answer input, its choices in the line's
//!   place.
//! - Point at the line or the answer input of a request the person answered is at the next one's,
//!   which waited behind it, whatever the input source: the person is answering. It is no move by
//!   itself, so nothing typed next is a draft. Not after a space's orchestrator answered, nor after a
//!   request went otherwise.

use oso_core::window::DockSlot;

use super::point::Kind;
use crate::app::App;
use crate::app::sessions::hosting::native::carrier::carrier;
use crate::sessions::worker::SessionKey;

impl App {
    /// What session `key`'s request waits at: a call's line or a question's answer input.
    pub(super) fn kind(&self, key: SessionKey) -> Kind {
        match self.asks_question(key) {
            true => Kind::Question,
            false => Kind::Call,
        }
    }

    /// Point goes to where session `key`'s request takes its answer: a call's line, which takes a
    /// free composer's place, or a question's answer input, which takes the composer's, with its
    /// choices in the line's. Not where the composer's window does not show, which the answer input
    /// would take. Whether it went.
    pub(super) fn go_to_place(&mut self, key: SessionKey) -> bool {
        if self.kind(key) == Kind::Call {
            return self.select_line(key);
        }
        let transcript = self.hosting.natives.map.get(&key).map(|n| n.buffer);
        let shows = transcript.is_some_and(|transcript| {
            carrier(&self.editor, transcript, DockSlot::Composer).is_some()
        });
        shows && self.go_to_answer_input(key)
    }

    /// As session `key`'s request shows in the place of one that was answered, point that was at
    /// that one's line or answer input is at this one's, the person answering: whatever the source
    /// (ADR 0182, "Several requests"). Not a move by itself: what is typed next is as at any.
    /// Whether it was kept.
    pub(super) fn point_kept(&mut self, key: SessionKey) -> bool {
        let requests = &mut self.hosting.natives.permissions.requests;
        if requests.kept.take_if(|kept| *kept == key).is_none() {
            return false;
        }
        if !self.go_to_place(key) {
            return false;
        }
        self.point_moved_by_oso();
        if let Some(waiting) = self.hosting.natives.permissions.requests.waiting(key) {
            waiting.goes.came();
        }
        self.note_current_card();
        self.request_redraw();
        true
    }

    /// The requests that were to show did: point kept for none of them is kept for no later one.
    pub(in crate::app::sessions::hosting::native::permissions) fn point_kept_for_none(&mut self) {
        self.hosting.natives.permissions.requests.kept = None;
    }
}
