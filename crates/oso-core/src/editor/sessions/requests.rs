//! What commands ask the host about sessions, and that a `session-resume` waits for a session's host to answer (ADR
//! 0341), for `C-g` to drop.
//!
//! Must not depend on: hosts, or who waits for them; the app asks, and looks here after each event.

use super::{Editor, SessionRequest};

impl Editor {
    /// A command asks the host for `request`.
    pub fn request_session(&mut self, request: SessionRequest) {
        self.sessions.requests.push(request);
    }

    /// What commands asked about sessions since the host last looked, oldest first.
    pub fn take_session_requests(&mut self) -> Vec<SessionRequest> {
        std::mem::take(&mut self.sessions.requests)
    }

    /// Says whether a `session-resume` waits for a host's answer now.
    pub fn set_resume_asks(&mut self, asks: bool) {
        self.sessions.resume_asks = asks;
    }

    /// Whether a `session-resume` waits for a host's answer, which `C-g` drops.
    pub fn resume_asks(&self) -> bool {
        self.sessions.resume_asks
    }
}
