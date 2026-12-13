//! What the app's other concerns read of the watch: a session's state as the worker last told
//! it and since when, its space's name, and the spaces, which a worktree session's joins (ADR
//! 0121 step 4). The agents' session tools read the same (step 6).
//!
//! Must not depend on: key presses or how a frame is drawn.

use std::time::Instant;

use super::Watch;
use crate::sessions::list::Tree;
use crate::sessions::spaces::Spaces;
use crate::sessions::state::{Reason, STARTUP_QUESTION, State};
use crate::sessions::worker::SessionKey;

impl Watch {
    /// The state the worker last told of session `key`, if it told one.
    pub(in crate::app) fn state(&self, key: SessionKey) -> Option<State> {
        self.known.get(&key).map(|known| known.state)
    }

    /// What session `key` asks the person, for agents ("A start that shows no prompt, as
    /// amended"): while it needs input, the fixed text of a start that shows no prompt, or the
    /// dialog's question a needs-input rule's own `recap` found, cleaned and cut to one line of
    /// [`MAX_CHARS`](crate::sessions::recap::MAX_CHARS). Never the title, nor any other row.
    pub(in crate::app) fn question(&self, key: SessionKey) -> Option<String> {
        let known = self.known.get(&key)?;
        match known.state {
            State::NeedsInput(Reason::Startup) => Some(STARTUP_QUESTION.to_owned()),
            State::NeedsInput(_) if known.asked && !known.recap.is_empty() => {
                Some(known.recap.clone())
            }
            _ => None,
        }
    }

    /// Since when session `key` is in the state the worker last told of it.
    pub(in crate::app) fn since(&self, key: SessionKey) -> Option<Instant> {
        self.known.get(&key).map(|known| known.since)
    }

    /// The slug of the space session `key` is in, as agents name it (ADR 0159).
    pub(in crate::app) fn space_slug(&self, key: SessionKey) -> Option<&str> {
        self.placed.get(&key).map(String::as_str)
    }

    /// What the selected window's modeline calls the space in front, cleaned as the list's
    /// fields are (ADR 0159); empty with none.
    pub(in crate::app) fn front_label(&self) -> String {
        (self.spaces.current())
            .and_then(|at| self.spaces.get(at))
            .map_or_else(String::new, |space| {
                crate::sessions::recap::clean(space.label())
            })
    }

    /// The spaces.
    pub(in crate::app) fn spaces(&self) -> &Spaces {
        &self.spaces
    }

    /// The tree `*Spaces*` shows, as it was last built: what a row's key reads (ADR 0275).
    pub(in crate::app) fn tree(&self) -> &Tree {
        self.list.tree()
    }

    /// The spaces, to hold a worktree in one or forget it.
    pub(in crate::app) fn spaces_mut(&mut self) -> &mut Spaces {
        &mut self.spaces
    }
}
