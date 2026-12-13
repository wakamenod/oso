//! Closing a space (ADR 0136, Q9, and "A chosen space is closed, as amended"): the person's
//! `space-close` and `A` on a space's row, and the archive and the stops an agent's
//! `space_close` shares with them (ADR 0219); and marking a space permanent, whose close by the
//! person asks first (ADR 0275).
//!
//! Must not depend on: key presses or how a frame is drawn.

use super::PROMPT_OPEN;
use super::printable;
use crate::app::App;
use crate::sessions::spaces::edit::{NotNamed, kept_open, sessions_to_stop};
use crate::sessions::spaces::stored::now_ms;
use crate::sessions::tools::close::pages_said;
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

    /// Closes open space `at`, in front or not, asking first if it is permanent.
    pub(in crate::app) fn close_space(&mut self, at: usize) {
        self.close_space_asked(at, false);
    }

    /// Closes open space `at`, in front or not: refused while a session of it works or needs
    /// input; its idle ones are stopped, and the space is archived. One the person marked
    /// permanent is closed only once they said `y` (`confirmed`). Closing one that is not in
    /// front leaves the front as it is. One closed already stays so.
    pub(in crate::app) fn close_space_asked(&mut self, at: usize, confirmed: bool) {
        let Some(space) = self.watch.spaces().get(at).filter(|space| space.is_open()) else {
            return;
        };
        if space.stored.permanent && !confirmed {
            let (id, name) = (space.id().clone(), self.space_label(at));
            let question = format!("Space {} is permanent: close it anyway?", printable(&name));
            match self.ask_confirm(question) {
                Ok(_) => self.hosting.spaces.close_asked = Some(id),
                Err(e) => self.editor.message(e.to_string()),
            }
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
        let Some(pages) = self.archive_space(at, idle, false) else {
            return self.editor.message(PROMPT_OPEN.to_owned());
        };
        self.editor.message(format!(
            "Space {name} closed{}; space-reopen opens it again",
            pages_said(pages)
        ));
    }

    /// Archives open space `at` and stops `idle`, those of its sessions that run, checked
    /// already, `quietly` as an agent's close does (ADR 0219) or as `k` does, and closes the
    /// web pages only it had (ADR 0253): how many, once archived; none while a prompt is open,
    /// which archives nothing. Its sessions are archived, those it stops and those stopped
    /// already, so a closed space leaves no stopped session behind (ADR 0275).
    pub(in crate::app) fn archive_space(
        &mut self,
        at: usize,
        idle: Vec<SessionKey>,
        quietly: bool,
    ) -> Option<usize> {
        let id = self.watch.spaces().get(at)?.id().clone();
        if self
            .watch
            .spaces_mut()
            .archive(&mut self.editor, at, now_ms())
            .is_err()
        {
            return None;
        }
        #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
        let pages = self.close_space_pages(&id);
        #[cfg(not(all(feature = "browser", target_os = "macos", target_arch = "aarch64")))]
        let pages = 0;
        // Its floating terminals go on as ordinary terminals (ADR 0297, Q11).
        self.space_floats_closed(&id);
        for &key in &idle {
            if quietly {
                self.stop_quietly(key);
            } else {
                self.hang_up_session(key);
            }
        }
        self.archive_space_sessions(at, &idle);
        // Nothing starts in it any more: no successor, and no orchestrator after its directory.
        self.forget_space_starts(at);
        self.sessions_touched();
        Some(pages)
    }
}

impl App {
    /// `space-toggle-permanent`: the space in front is marked permanent, or no longer
    /// (ADR 0275). An archived space is not in front, and is not marked.
    pub(super) fn toggle_permanent(&mut self) {
        let Some(at) = self.watch.spaces().current() else {
            return self.editor.message("No space is in front".to_owned());
        };
        let Some(space) = self.watch.spaces().get(at).filter(|space| space.is_open()) else {
            return self.editor.message("No open space is in front".to_owned());
        };
        let permanent = !space.stored.permanent;
        let name = printable(&self.space_label(at));
        self.watch
            .spaces_mut()
            .set_permanent(at, permanent, now_ms());
        self.editor.message(if permanent {
            format!("Space {name} is now permanent: no agent closes it")
        } else {
            format!("Space {name} is no longer permanent")
        });
    }
}

impl App {
    /// Archives the sessions of space `at` not archived yet: `stopping`, and those that do not
    /// run. Their images go, and their buffers close once they ended and nothing keeps them
    /// (ADR 0275).
    pub(in crate::app) fn archive_space_sessions(&mut self, at: usize, stopping: &[SessionKey]) {
        let keys: Vec<SessionKey> = (self.hosting.table().iter())
            .filter(|s| !s.archived && (!s.runs() || stopping.contains(&s.key)))
            .filter(|s| self.space_of_session(s) == Some(at))
            .map(|s| s.key)
            .collect();
        if keys.is_empty() {
            return;
        }
        for key in keys {
            let Some(session) = self.hosting.table.get_mut(key) else {
                continue;
            };
            session.archived = true;
            let id = session.id.clone();
            self.drop_session_images(id);
            self.archived_buffers_close(key);
        }
        self.remember_sessions();
    }
}
