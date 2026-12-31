//! What a session's `device_ask` has of the session tools' rules (ADR 0382): one question of an agent's at
//! a time, the session's rate of calls that ask or change, and the trust of its project. The ask itself is the device pane's.
//!
//! Must not depend on: a device, a loan or a prompt.

use std::path::PathBuf;
use std::time::Instant;

use super::super::super::App;
use crate::channel::Connection;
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

    /// The directory the session of `connection` runs in and its project's root, if the person trusts that
    /// project now.
    pub(in crate::app) fn trusted_place_of(
        &self,
        connection: Connection,
    ) -> Option<(PathBuf, PathBuf)> {
        let caller = self.caller_of(self.hosting.table.by_connection(connection)?);
        let root = self.caller_root(&caller)?;
        Some((caller.runs_in, root.path().to_owned()))
    }
}
