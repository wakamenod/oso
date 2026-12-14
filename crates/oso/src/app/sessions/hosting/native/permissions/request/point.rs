//! What a native session's request waits at, and oso's own moves of point to it (ADR 0182, as ADR
//! 0315 amends "Point"): point goes to a request's line or answer input only as the person goes there,
//! by `C-c C-j`, `C-x o` or a click, or where it was kept for the next request as the person answered
//! the one before; never by itself as the request comes.
//!
//! Must not depend on: how a frame is drawn.

use crate::app::{App, UserEvent};

/// What waits for an answer at a request's place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app::sessions::hosting::native::permissions::request) enum Kind {
    /// A call's line, which takes keys, not text.
    Call,
    /// A question's choices and answer input, where what types is an answer of one's own.
    Question,
}

impl App {
    /// oso moved point: a key held down does nothing more where it went.
    pub(super) fn point_moved_by_oso(&mut self) {
        self.held_key.point_moved();
        // The input method is as it is wanted there, before the next key.
        self.waker.send(UserEvent::AgentDeadline);
    }
}
