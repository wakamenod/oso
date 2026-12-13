//! `space-switch` and `RET` on a space's row (ADR 0254): the space in front, then its
//! orchestrator shown, else the first session its section of `*Spaces*` lists that has a
//! terminal; with neither, its windows as it left them. A session another space holds, as an
//! orchestrator whose record names no space may, is not shown: that would leave the space asked
//! for.
//!
//! Must not depend on: how a frame is drawn, or key presses.

use std::time::Instant;

use oso_core::buffer::BufferId;

use crate::app::App;
use crate::sessions::list::Key;
use crate::sessions::worker::SessionKey;

impl App {
    /// Puts space `at` in front, the one in front too, and shows its orchestrator, else the
    /// first session of its rows that can be shown (ADR 0254). A switch a prompt refused shows
    /// nothing.
    pub(in crate::app) fn jump_to_space(&mut self, at: usize) {
        if self.watch.spaces.current() != Some(at) {
            self.enter_space(at);
            if self.watch.spaces.current() != Some(at) {
                return;
            }
        }
        if let Some(key) = self.switch_session(at) {
            self.show_session(key);
        }
    }

    /// The session a switch to space `at` shows: its orchestrator, else the first session of
    /// its rows that can be shown.
    fn switch_session(&mut self, at: usize) -> Option<SessionKey> {
        let orchestrator = self.orchestrator_of(at).filter(|&key| self.is_of(key, at));
        orchestrator.or_else(|| self.topmost_of(at))
    }

    /// The buffer of the session a switch to space `at` shows, if it has one (ADR 0292): a
    /// file an agent opens in the space while it is away goes beside it, so that the switch
    /// finds it shown and keeps the file in view.
    pub(in crate::app) fn switch_session_buffer(&mut self, at: usize) -> Option<BufferId> {
        let key = self.switch_session(at)?;
        let buffer = self.hosting.table().get(key)?.buffer?;
        self.editor.buffer(buffer).is_some().then_some(buffer)
    }

    /// Whether hosted session `key` is space `at`'s, as `show_session` places it.
    fn is_of(&self, key: SessionKey, at: usize) -> bool {
        (self.hosting.table().get(key))
            .is_some_and(|session| self.space_of_session(session) == Some(at))
    }

    /// The first session of space `at`'s rows, as its section of `*Spaces*` lists them
    /// whatever is folded, that oso hosts with a buffer to show.
    fn topmost_of(&mut self, at: usize) -> Option<SessionKey> {
        let id = self.watch.spaces.get(at)?.id().clone();
        let tree = self.sessions_tree();
        let entries = self.session_entries(Instant::now());
        let table = self.hosting.table();
        let shows = |key: SessionKey| {
            table.get(key).is_some_and(|session| {
                !session.archived
                    && session
                        .buffer
                        .is_some_and(|b| self.editor.buffer(b).is_some())
            })
        };
        (tree.space_order(&id, &entries).into_iter()).find_map(|key| match key {
            Key::Hosted(key) => (shows(key) && self.is_of(key, at)).then_some(key),
            Key::External(_) => None,
        })
    }
}
