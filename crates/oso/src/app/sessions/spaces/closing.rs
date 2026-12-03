//! Closing a space (ADR 0136, Q9, and "A chosen space is closed, as amended"): the person's
//! `space-close` and `A` on a space's row, and the archive and the stops an agent's
//! `space_close` shares with them (ADR 0219).
//!
//! Must not depend on: key presses or how a frame is drawn.

use super::PROMPT_OPEN;
use super::printable;
use crate::app::App;
use crate::sessions::spaces::edit::{NotNamed, kept_open, sessions_to_stop};
use crate::sessions::spaces::stored::now_ms;
use crate::sessions::worker::SessionKey;

impl App {
    /// `space-close`: the open space its answer names is closed.
    pub(super) fn close_named_space(&mut self, name: &str) {
        match self.watch.spaces().open_named(name) {
            Ok(at) => self.close_space(at),
            Err(NotNamed::Nothing) => self
                .editor
                .message(format!("No open space {}", printable(name))),
            Err(NotNamed::Several) => self.editor.message(format!(
                "Two open spaces are called {}: A on a row of *Spaces* closes that one",
                printable(name)
            )),
        }
    }

    /// Closes open space `at`, in front or not: refused while a session of it works or needs
    /// input; its idle ones are stopped, and the space is archived. Closing one that is not in
    /// front leaves the front as it is. One closed already stays so.
    pub(in crate::app) fn close_space(&mut self, at: usize) {
        if !(self.watch.spaces().get(at)).is_some_and(crate::sessions::spaces::Space::is_open) {
            return;
        }
        let sessions: Vec<_> = self
            .hosting
            .table()
            .iter()
            .filter(|session| session.runs() && self.space_of_session(session) == Some(at))
            // The state the list shows: a session whose screen was not judged yet is idle.
            .map(|session| (session.key, session.name.clone(), self.shown_state(session)))
            .collect();
        let idle = match sessions_to_stop(sessions) {
            Ok(idle) => idle,
            Err(who) => {
                let space = self.space_label(at);
                return self
                    .editor
                    .message(kept_open(&printable(&who), &printable(&space)));
            }
        };
        let name = self.space_label(at);
        if !self.archive_space(at, idle, false) {
            return self.editor.message(PROMPT_OPEN.to_owned());
        }
        self.editor
            .message(format!("Space {name} closed; space-reopen opens it again"));
    }

    /// Archives open space `at` and stops `idle`, those of its sessions that run, checked
    /// already, `quietly` as an agent's close does (ADR 0219) or as `k` does: whether it was
    /// archived, which it is not while a prompt is open.
    pub(in crate::app) fn archive_space(
        &mut self,
        at: usize,
        idle: Vec<SessionKey>,
        quietly: bool,
    ) -> bool {
        if self
            .watch
            .spaces_mut()
            .archive(&mut self.editor, at, now_ms())
            .is_err()
        {
            return false;
        }
        for key in idle {
            if quietly {
                self.stop_quietly(key);
            } else {
                self.hang_up_session(key);
            }
        }
        // Nothing starts in it any more: no successor, and no orchestrator after its directory.
        self.forget_space_starts(at);
        self.sessions_touched();
        true
    }
}
