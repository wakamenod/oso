//! Whom the message that waits goes to (ADR 0122, step 12, as amended): the words its header and
//! the echo area say, worked out again as the sessions change.
//!
//! Must not depend on: the network or files, as the app's event loop runs it.

use super::super::super::App;
use super::{Orchestrator, Origin};

impl App {
    /// Whom a message from `origin` goes to when none is named: `to NAME`, or that no session is
    /// there yet, or that the space's orchestrator is not running.
    pub(super) fn message_target(&self, origin: &Origin) -> String {
        if let Some(key) = self.message_session(origin) {
            return format!("to {}", self.review_session_name(key));
        }
        let orchestrator = match origin {
            Origin::Review(review) => self.review_orchestrator(*review),
            Origin::Pull(_) => None,
        };
        match orchestrator {
            Some(Orchestrator::Stopped { name, .. } | Orchestrator::NoTerminal { name }) => {
                format!("to orchestrator {name}, which is not running")
            }
            _ => "to no session yet".to_owned(),
        }
    }

    /// Says in the header of the message that waits whom it goes to now. Returns whether that
    /// changed, which needs a frame.
    pub(in crate::app) fn note_message_target(&mut self) -> bool {
        let Some(waiting) = &self.reviews.sending.message else {
            return false;
        };
        let (buffer, to) = (waiting.buffer, self.message_target(&waiting.origin));
        let Some(shown) = self.editor.buffer(buffer) else {
            return false;
        };
        if shown.mode_note() == to {
            return false;
        }
        self.editor.set_mode_note(buffer, to);
        true
    }
}
