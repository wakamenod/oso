//! A worker whose turn ended goes on with a message of its own queue (ADR 0302, section 1, as
//! amended): that end is held, and wakes once the worker goes on no more, by whatever way that
//! came.
//!
//! Must not depend on: key presses or how a frame is drawn.
//!
//! - Looked at after each event rather than told: a message taken back, refused or paused, an
//!   interrupt, a stop, and a session that is gone all leave the worker with nothing to go on with,
//!   and no wake is lost.
//! - Claude Code and opencode alike: the queue is oso's own. What Claude Code queues in its own
//!   interface is not known here.

use super::{Native, Turn};
use crate::app::App;
use crate::sessions::identity::SessionId;
use crate::sessions::spaces::SpaceId;
use crate::sessions::worker::SessionKey;

impl Turn {
    /// A message that waited starts the next turn: the end not kept yet was not the last.
    pub(in crate::app::sessions::hosting::native) fn sent_on(&mut self) {
        self.goes_on |= !self.ends.is_empty();
    }
}

impl Native {
    /// Whether the ends to be kept now are followed by a message that waited: one went, or the next
    /// goes by itself.
    pub(super) fn takes_going_on(&mut self) -> bool {
        std::mem::take(&mut self.turn.goes_on) || self.composing.queue().goes_by_itself()
    }

    /// Whether a turn runs, or comes with no word of the person's.
    pub(super) fn goes_on(&self) -> bool {
        self.stream.is_some()
            && (self.composing.busy
                || self.composing.queue().goes_by_itself()
                // Held on opencode, as its work goes on.
                || !self.turn.ends.is_empty())
    }
}

impl App {
    /// Whether a worker of space `at` other than `key`, native or TUI, is in a turn.
    pub(super) fn workers_working(&self, at: usize, key: Option<SessionKey>) -> bool {
        (self.hosting.table().iter())
            .filter(|session| Some(session.key) != key)
            .filter(|session| self.wake_space_of(session).is_some_and(|(of, _)| of == at))
            .any(|session| {
                (self.hosting.natives.map.get(&session.key))
                    .is_some_and(|native| native.composing.busy || native.goes_on())
                    || self.tui_working(session.key)
            })
    }

    /// The held ends of the workers that go on no more wake.
    pub(super) fn let_go_ended(&mut self) {
        let spaces = &self.hosting.natives.waking.spaces;
        let held: Vec<(SpaceId, SessionId)> = (spaces.iter())
            .flat_map(|(space, wakes)| wakes.going_on().map(|id| (space.clone(), id.clone())))
            .collect();
        for (space, id) in held {
            let key = (self.hosting.table().iter())
                .find(|session| session.id == id)
                .map(|session| session.key);
            // One a restart carries is not here yet.
            if key.is_some_and(|key| {
                let native = self.hosting.natives.map.get(&key);
                native.is_some_and(Native::goes_on) || self.native_awaited(key)
            }) {
                continue;
            }
            let at = self.watch.spaces().find(&space);
            let working = at.is_some_and(|at| self.workers_working(at, key));
            if let Some(wakes) = self.hosting.natives.waking.spaces.get_mut(&space) {
                wakes.over(&id, working);
            }
            if let Some(at) = at {
                self.draw_wake(at);
            }
        }
    }
}
