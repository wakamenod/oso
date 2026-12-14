//! oso's own moves of point to a native session's request (ADR 0182, as ADR 0315 amends "Point"):
//! point goes to a request's line, or a call's questions' float, only as the person goes there, by
//! `C-c C-j`, `C-x o` or a click, or to the line where it was kept for the next request as the
//! person answered the one before; never by itself as the request comes (ADR 0310).
//!
//! Must not depend on: how a frame is drawn.

use crate::app::{App, UserEvent};

impl App {
    /// oso moved point: a key held down does nothing more where it went.
    pub(super) fn point_moved_by_oso(&mut self) {
        self.held_key.point_moved();
        // The input method is as it is wanted there, before the next key.
        self.waker.send(UserEvent::AgentDeadline);
    }
}
