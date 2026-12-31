//! What a session's `device_ask` has of the session tools' rules (ADR 0382): one question of an agent's at
//! a time, and the session's rate of calls that ask or change. The ask itself is the device pane's.
//!
//! Must not depend on: a device, a loan or a prompt.

use std::time::Instant;

use super::super::super::App;
use crate::sessions::identity::SessionId;
use crate::sessions::tools::QUESTION_WAITS;

impl App {
    /// Lets a `device_ask` of `session`'s through, or says why not.
    pub(in crate::app) fn admit_device_ask(&mut self, session: &SessionId) -> Result<(), String> {
        if self.agent_question_waits() || !self.editor.waiting_prompts().is_empty() {
            return Err(QUESTION_WAITS.into());
        }
        (self.hosting.tools.guard)
            .admit(session, "device_ask", "", Instant::now())
            .map_err(|refusal| refusal.why())
    }
}
