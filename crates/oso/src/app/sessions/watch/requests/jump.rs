//! `space-switch` and `RET` on a space's row (ADR 0254): the space in front, then its
//! orchestrator shown, else the first session its section of `*Spaces*` lists that has a
//! terminal; with neither, its windows as it left them. A session another space holds, as an
//! orchestrator whose record names no space may, is not shown: that would leave the space asked
//! for. And the switch itself, which keeps what the space left showed.
//!
//! Must not depend on: how a frame is drawn, or key presses.

use std::time::Instant;

use oso_core::buffer::BufferId;

use super::{PROMPT_OPEN, tree_buffer};
use crate::app::App;
use crate::sessions::list::Key;
use crate::sessions::spaces::Refused;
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

    /// Switches to space `at`, keeping the file buffer shown last in the space left. Nothing
    /// while spaces are off (ADR 0194): what asked shows its buffer in the frame's tree.
    pub(in crate::app) fn enter_space(&mut self, at: usize) {
        if self.watch.spaces.is_off() {
            return;
        }
        // The review layout leaving the frame keeps its state (ADR 0184).
        self.keep_review_layout_state();
        self.note_space_left();
        self.fill_first_entry(at);
        if self.watch.spaces.enter(&mut self.editor, at) == Err(Refused) {
            self.editor.message(PROMPT_OPEN);
        }
        // The modeline names the space in front (ADR 0159), and the space prompts' lists are its
        // or begin with it.
        self.sessions_touched();
    }

    /// The space in front, as the frame's tree leaves it, keeps the session or the file buffer
    /// the tree's window shows, for its next first entry.
    pub(in crate::app) fn note_space_left(&mut self) {
        let shown = tree_buffer(&mut self.editor);
        let is_session = self.hosting.table().by_buffer(shown).is_some();
        if let Some(from) = self.watch.spaces.current() {
            let (session, file) = if is_session {
                (Some(shown), None)
            } else {
                (None, Some(shown))
            };
            self.watch.spaces.showed(from, session, file);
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
