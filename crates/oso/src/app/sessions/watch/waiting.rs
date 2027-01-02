//! `C-c C-j` and `C-c a n` carried out (ADR 0315, ADR 0121, as amended): to the next of what waits
//! for the person, a session's own request or an agent's question, in the order `sessions::waits`
//! gives. `C-c a n` leaves the agents' questions out.
//!
//! Must not depend on: how a frame is drawn, or key presses.
//!
//! - The request of the native session point is in comes before all of it, while point is not on it,
//!   and while it still waits under point, as it came there by itself: going to it ends that wait.
//! - What it goes to takes the person's next key once a frame showed it ("A going takes no wait"):
//!   `note_agent_questions` runs at once, before that key.

use std::collections::{BTreeMap, HashMap};
use std::time::Instant;

use oso_core::minibuffer::PromptId;

use crate::app::App;
use crate::sessions::state::State;
use crate::sessions::waits::{self, Wait};
use crate::sessions::worker::SessionKey;

/// Something that waits, to go to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum To {
    Session(SessionKey),
    Ask(PromptId),
}

/// When each thing that waits was gone to, and since when each agent's question waits.
#[derive(Debug, Default)]
pub(super) struct Waits {
    sessions: HashMap<SessionKey, Instant>,
    asks: BTreeMap<PromptId, (Instant, Option<Instant>)>,
}

impl App {
    /// After each event: notes the agent's questions that wait, and the one the person is at.
    pub(in crate::app) fn note_asks(&mut self) {
        let asks = &mut self.watch.waits.asks;
        let waiting = self.editor.waiting_prompts();
        let at = (self.editor.prompt()).filter(|prompt| prompt.from_agent());
        if waiting.is_empty() && at.is_none() {
            asks.clear();
            return;
        }
        let now = Instant::now();
        asks.retain(|id, _| {
            at.is_some_and(|prompt| prompt.id() == *id)
                || waiting.iter().any(|prompt| prompt.id() == *id)
        });
        for prompt in waiting {
            asks.entry(prompt.id()).or_insert((now, None));
        }
        if let Some(prompt) = at {
            asks.entry(prompt.id()).or_insert((now, None)).1 = Some(now);
        }
    }

    /// Goes to the next that waits for the person, sessions alone if `sessions_only`. With nothing
    /// waiting it says so, unless `quiet`.
    pub(in crate::app::sessions) fn go_to_waiting(&mut self, sessions_only: bool, quiet: bool) {
        let here = self.session_here();
        if let Some(key) = here {
            self.went_to(key);
            if self.request_waits_off_point(key) || self.request_at_point_holds(key) {
                self.go_to_own_request(key);
                return;
            }
        }
        match waits::next(self.waits_to_go_to(sessions_only)) {
            // It waits, and no prompt is open, so it opens.
            Some(To::Ask(id)) => {
                if self.editor.go_to_waiting_prompt(id).is_ok() {
                    self.note_agent_questions();
                }
            }
            // Point is at its request already, which takes the next key (ADR 0315).
            Some(To::Session(key)) if here == Some(key) && self.own_request_shows(key) => {
                self.go_to_own_request(key);
            }
            Some(To::Session(key)) if here == Some(key) => {
                self.editor.message("This session waits: answer it here");
            }
            Some(To::Session(key)) => {
                if let Some(left) = here {
                    self.leave_questions(left);
                }
                self.show_session(key);
                self.went_to(key);
                if self.request_waits_off_point(key) {
                    self.go_to_own_request(key);
                }
            }
            // Then to what a session told them, which waits for no answer (ADR 0393).
            None if !sessions_only && self.go_to_notice(here) => {}
            None => self.say_none_to_go_to(sessions_only, quiet),
        }
        self.request_redraw();
    }

    /// All that waits and can be gone to, sessions alone if `sessions_only`.
    pub(super) fn waits_to_go_to(&mut self, sessions_only: bool) -> Vec<Wait<To>> {
        let mut waiting: Vec<Wait<To>> = self.waiting_sessions();
        if !sessions_only {
            let asks = self.editor.waiting_prompts().iter().filter_map(|prompt| {
                let &(since, gone_to) = self.watch.waits.asks.get(&prompt.id())?;
                Some(Wait {
                    what: To::Ask(prompt.id()),
                    since,
                    gone_to,
                })
            });
            waiting.extend(asks);
        }
        waiting
    }

    /// The session the tree's selected window is of: its terminal, its conversation, or what is
    /// docked under that.
    pub(super) fn session_here(&self) -> Option<SessionKey> {
        let window = self.editor.tiled().0;
        let buffer = window.docked().map_or(window.buffer(), |(host, _)| host);
        (self.hosting.table().by_buffer(buffer)).map(|session| session.key)
    }

    fn went_to(&mut self, key: SessionKey) {
        self.watch.waits.sessions.insert(key, Instant::now());
    }

    /// The hosted sessions that need input and have a buffer to show.
    fn waiting_sessions(&mut self) -> Vec<Wait<To>> {
        let (known, table) = (&self.watch.known, self.hosting.table());
        (self.watch.waits.sessions).retain(|key, _| known.contains_key(key));
        let gone = &self.watch.waits.sessions;
        (known.iter())
            .filter(|(_, known)| matches!(known.state, State::NeedsInput(_)))
            .filter(|(key, _)| {
                table
                    .get(**key)
                    .is_some_and(|session| !session.archived && session.buffer.is_some())
            })
            .map(|(key, known)| Wait {
                what: To::Session(*key),
                since: known.since,
                // Gone to before it came to wait is not gone to.
                gone_to: gone.get(key).copied().filter(|at| *at >= known.since),
            })
            .collect()
    }

    /// Nothing that waits can be gone to: what the modeline's mark counts besides, or nothing.
    fn say_none_to_go_to(&mut self, sessions_only: bool, quiet: bool) {
        let unshown = self.watch.known.iter().find_map(|(key, known)| {
            let session = self.hosting.table().get(*key)?;
            let waits = matches!(known.state, State::NeedsInput(_)) && !session.archived;
            waits.then_some(*key)
        });
        if let Some(key) = unshown {
            // It says that the session has no terminal yet.
            return self.show_session(key);
        }
        let outside = (self.watch.externals.iter())
            .find(|entry| !entry.archived && matches!(entry.state, State::NeedsInput(_)))
            .map(|entry| format!("{} waits outside oso", entry.name));
        match outside {
            Some(said) => self.editor.message(said),
            None if quiet => {}
            None if sessions_only => self.editor.message("No session needs input"),
            None => self.editor.message("Nothing waits for you"),
        }
    }
}
