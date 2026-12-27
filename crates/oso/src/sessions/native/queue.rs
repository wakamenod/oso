//! The messages the person sends a native session, and when each goes (ADR 0165, step 2, the
//! author's Q1 (a)): at once while the session is idle, else held by oso until it is, shown grey
//! at the end of the transcript, taken back, edited in their place, dropped or moved there, and
//! sent one a turn. These are the rules; the caller says where the session is, and carries out
//! what they come to. `render::queue_rows` draws them.
//!
//! Must not depend on: threads, the stream or the UI.
//!
//! - oso writes to the session only while it is idle: a send while a turn runs, oso's or one it
//!   did not start, is queued, and so is one while the process starts or has ended.
//! - But for the person's steer (ADR 0303): [`Queue::steer`] gives their text to write into the
//!   turn under way. It is a send instead where [`Queue::steers`] says why, so that a message
//!   never passes those that wait.
//! - At most [`MAX_QUEUED`] wait, and no message is longer than [`MAX_MESSAGE`] bytes or empty,
//!   an edit put back too. A refused send changes nothing.
//! - One goes at a time, the first, once the session is idle, and never one the person edits:
//!   the next waits until the edit is put back or given up.
//! - Nothing queued goes while a restart is under way; what the person sends then goes, as they
//!   asked. An exit or a restart that only waits for the sessions to be idle holds nothing: the
//!   exit would lose what is queued, and the restart refuse it.
//! - The queue pauses when the process ends, and when a delivery fails, the person's or the
//!   queue's: nothing queued goes until the person sends again, which goes on with the queue,
//!   or, once it runs again, sends nothing, which sends the next once the session is idle.
//! - An interrupt pauses it the same way (step 2c). A send now (`C-u C-c C-c`) while a turn
//!   runs goes first, ahead of the queue, once the interrupted turn ends; the queue then goes
//!   on, as after any send (the author's Q1 (a)). With no turn to interrupt, it is a send. After
//!   steers not read yet it is written at once ([`Queue::steer_now`]), so that the order stays.

use std::collections::VecDeque;

pub use super::super::stream::MAX_MESSAGE;

/// The most messages that wait.
pub const MAX_QUEUED: usize = 20;

/// A message that waits, by an id of its own, as its row is known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Queued {
    pub id: u64,
    pub text: String,
}

/// The queue of one session.
#[derive(Debug, Default)]
pub struct Queue {
    waiting: VecDeque<Queued>,
    next_id: u64,
    paused: Option<Pause>,
    /// The message the person edits in its place, by its id.
    editing: Option<u64>,
}

/// Why nothing queued goes until the person sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pause {
    /// The process ended.
    Ended,
    /// A message was not written, or the process runs again after it ended: an empty send
    /// goes on.
    Held,
}

/// Where the session's process is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Run {
    /// Being started: what is sent waits for its first turn's end.
    Starting,
    /// It runs and takes messages.
    Running,
    /// It ended, or never ran here.
    Ended,
}

/// Where the session is, as the caller knows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Turn {
    /// A turn is under way: oso's, or one it did not start.
    pub busy: bool,
    pub run: Run,
    /// A restart is under way, or this instance still takes over (ADR 0165, part 4b): nothing
    /// queued goes, as the restart ends the sessions. An exit or a restart that only waits for
    /// the sessions is not this (amended 2026-11-29).
    pub leaving: bool,
}

/// What a send of the composer's text comes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sent {
    /// Write the person's text to the session now; it stays in the composer until it went.
    Now(String),
    /// Write the person's text into the turn under way; it stays in the composer until it went.
    Steered(String),
    /// Write the queue's first now, the person having sent nothing.
    Next(String),
    /// Queued, this many waiting now.
    Queued(usize),
    /// The edited message is back in its place.
    PutBack,
    /// The paused queue goes on, once the turn under way ends.
    Resumed,
    /// Interrupt the turn under way, then write the person's text, which the agent reads after the
    /// messages it has not read yet.
    Interrupts(String),
    /// Put first, to go once the turn under way ends: interrupt it. This many wait now.
    Ahead(usize),
    /// Nothing changes.
    Refused(Refusal),
}

/// Why a send was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    Empty,
    TooLong,
    Full,
    /// A queued message is edited in the composer: it is put back first.
    Editing,
}

/// Why a message does not go into the turn under way, but is sent as [`Queue::send`] has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotSteered {
    /// No turn runs that could take it.
    NoTurn,
    /// A queued message is edited in the composer.
    Editing,
    /// The person's messages wait, and it keeps their order.
    Behind,
    /// It is a slash command, which runs between turns.
    Command,
    /// As many as may be sent and not read yet are.
    Unread,
    /// The agent has not answered whether the last one went into the turn, and takes one at a time.
    Waits,
    /// The agent takes messages only between turns, or is not known to take them in one.
    Unable,
}

/// Why the queue's first does not go now, for the log (no message's text is in it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Held {
    /// Nothing waits.
    Empty,
    /// A turn is under way.
    Busy,
    /// The process does not run: it starts, or it ended.
    NotRunning(Run),
    /// A restart is under way.
    Leaving,
    /// The queue waits for the person.
    Paused(Pause),
    /// The person edits the first in its place.
    Editing,
}

/// Which way a message moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Move {
    Up,
    Down,
}

impl Queue {
    /// The messages that wait, the next first.
    pub fn waiting(&self) -> impl ExactSizeIterator<Item = &Queued> {
        self.waiting.iter()
    }

    pub fn is_empty(&self) -> bool {
        self.waiting.is_empty()
    }

    /// Why nothing queued goes until the person sends, if it does not.
    pub fn paused(&self) -> Option<Pause> {
        self.paused
    }

    /// The message the person edits in its place, if one is.
    pub fn editing(&self) -> Option<u64> {
        self.editing
    }

    /// The person sends `text` as `turn` has the session: written now, queued, put back in
    /// place of the message edited, or refused.
    pub fn send(&mut self, text: String, turn: Turn) -> Sent {
        if text.len() > MAX_MESSAGE {
            return Sent::Refused(Refusal::TooLong);
        }
        let empty = text.trim().is_empty();
        if let Some(id) = self.editing {
            if empty {
                return Sent::Refused(Refusal::Empty);
            }
            self.editing = None;
            if let Some(at) = self.at(id) {
                self.waiting[at].text = text;
            }
            return Sent::PutBack;
        }
        if empty {
            let resumes = self.paused.is_some() && turn.run == Run::Running;
            if !resumes || self.waiting.is_empty() {
                return Sent::Refused(Refusal::Empty);
            }
            self.paused = None;
            return match self.idle(turn) {
                Some(text) => Sent::Next(text),
                None => Sent::Resumed,
            };
        }
        // The person's send goes on with a paused queue, while the process runs.
        self.fresh(text, turn, true)
    }

    /// The person sends `text` into the turn under way, if it [`Queue::steers`], else as
    /// [`Queue::send`]. `able` says whether the session takes this text so.
    pub fn steer(&mut self, text: String, turn: Turn, able: Result<(), NotSteered>) -> Sent {
        let refused = text.len() > MAX_MESSAGE || text.trim().is_empty();
        if refused || self.steers(turn, able).is_err() {
            return self.send(text, turn);
        }
        // A send goes on with a paused queue, which is empty here.
        self.paused = None;
        Sent::Steered(text)
    }

    /// Whether a message goes into the turn under way as `turn` has the session, or why not;
    /// `able` as in [`Queue::steer`].
    pub fn steers(&self, turn: Turn, able: Result<(), NotSteered>) -> Result<(), NotSteered> {
        if self.editing.is_some() {
            return Err(NotSteered::Editing);
        }
        if !turn.busy || turn.run != Run::Running {
            return Err(NotSteered::NoTurn);
        }
        if !self.waiting.is_empty() {
            return Err(NotSteered::Behind);
        }
        able
    }

    /// A message the person confirmed elsewhere, as a review's question in oso's prompt
    /// (ADR 0163; ADR 0165, part 2f): as [`Queue::send`] sends a new one, but that a message
    /// edited in the composer stays as it is, and a paused queue stays paused, as only the
    /// person's own send goes on with it.
    pub fn send_confirmed(&mut self, text: String, turn: Turn) -> Sent {
        if text.len() > MAX_MESSAGE {
            return Sent::Refused(Refusal::TooLong);
        }
        if text.trim().is_empty() {
            return Sent::Refused(Refusal::Empty);
        }
        self.fresh(text, turn, false)
    }

    /// A new message `text`, not empty and not edited, sent now or queued; a paused queue
    /// going on with it if it `resumes`, while the process runs.
    fn fresh(&mut self, text: String, turn: Turn, resumes: bool) -> Sent {
        let now = turn.run == Run::Running && !turn.busy;
        if !now && self.waiting.len() >= MAX_QUEUED {
            return Sent::Refused(Refusal::Full);
        }
        if resumes && turn.run != Run::Ended {
            self.paused = None;
        }
        if now {
            return Sent::Now(text);
        }
        self.next_id += 1;
        let id = self.next_id;
        self.waiting.push_back(Queued { id, text });
        if turn.run == Run::Ended {
            self.paused = Some(Pause::Ended);
        }
        Sent::Queued(self.waiting.len())
    }

    /// The person sends `text` now, interrupting the turn under way: put first, to go once it
    /// ends, the queue going on after it. With no turn to interrupt, it is [`Queue::send`].
    pub fn send_now(&mut self, text: String, turn: Turn) -> Sent {
        if self.editing.is_some() {
            return Sent::Refused(Refusal::Editing);
        }
        if !(turn.busy && turn.run == Run::Running) {
            return self.send(text, turn);
        }
        self.ahead(text)
    }

    /// As [`Queue::send_now`], with messages sent into the turn that the agent has not read: it starts
    /// the next turn with those once this one is interrupted, so `text` is written after them, not
    /// held for that turn's end. `able` as in [`Queue::steer`].
    pub fn steer_now(&mut self, text: String, turn: Turn, able: Result<(), NotSteered>) -> Sent {
        let refused = text.len() > MAX_MESSAGE || text.trim().is_empty();
        let runs = turn.busy && turn.run == Run::Running;
        if refused || !runs || able.is_err() || self.editing.is_some() {
            return self.send_now(text, turn);
        }
        self.paused = None;
        Sent::Interrupts(text)
    }

    /// Puts `text` first, to go once the session is idle, the queue going on after it, whatever the
    /// person edits meanwhile: that goes back in its place.
    pub fn ahead(&mut self, text: String) -> Sent {
        if text.len() > MAX_MESSAGE {
            return Sent::Refused(Refusal::TooLong);
        }
        if text.trim().is_empty() {
            return Sent::Refused(Refusal::Empty);
        }
        if self.waiting.len() >= MAX_QUEUED {
            return Sent::Refused(Refusal::Full);
        }
        self.next_id += 1;
        let id = self.next_id;
        self.waiting.push_front(Queued { id, text });
        self.paused = None;
        Sent::Ahead(self.waiting.len())
    }

    /// The person interrupted the turn under way: nothing queued goes until they send.
    pub fn interrupted(&mut self) {
        if !self.waiting.is_empty() {
            self.paused = Some(Pause::Held);
        }
    }

    /// The message to write now that `turn` has the session idle: the first, out of the queue,
    /// unless the queue is paused or the person edits it.
    pub fn idle(&mut self, turn: Turn) -> Option<String> {
        if self.held(turn).is_some() {
            return None;
        }
        self.waiting.pop_front().map(|queued| queued.text)
    }

    /// Why [`Queue::idle`] gives nothing as `turn` has the session, or `None` when it gives
    /// the first.
    pub fn held(&self, turn: Turn) -> Option<Held> {
        let Some(first) = self.waiting.front() else {
            return Some(Held::Empty);
        };
        Some(if turn.busy {
            Held::Busy
        } else if turn.run != Run::Running {
            Held::NotRunning(turn.run)
        } else if turn.leaving {
            Held::Leaving
        } else if let Some(pause) = self.paused {
            Held::Paused(pause)
        } else if self.editing == Some(first.id) {
            Held::Editing
        } else {
            return None;
        })
    }

    /// Whether the first goes by itself once the session is idle: nothing waits for the person.
    pub fn goes_by_itself(&self) -> bool {
        (self.waiting.front())
            .is_some_and(|first| self.paused.is_none() && self.editing != Some(first.id))
    }

    /// What [`Queue::send`] or [`Queue::idle`] gave was not written: the queue's own goes back
    /// first (`Some`), the person's stays in the composer (`None`), and the queue waits for
    /// the person either way.
    pub fn failed(&mut self, queued: Option<String>) {
        if let Some(text) = queued {
            self.next_id += 1;
            let id = self.next_id;
            self.waiting.push_front(Queued { id, text });
        }
        self.paused = Some(Pause::Held);
    }

    /// The process runs again after it ended (a resume): the queue still waits for the
    /// person, whose empty send now goes on with it.
    pub fn resumed(&mut self) {
        if self.paused == Some(Pause::Ended) {
            self.paused = Some(Pause::Held);
        }
    }

    /// The process ended: nothing queued goes until the person sends.
    pub fn ended(&mut self) {
        self.paused = (!self.waiting.is_empty()).then_some(Pause::Ended);
    }

    /// Takes message `id` out, for the composer.
    pub fn take_back(&mut self, id: u64) -> Option<String> {
        let at = self.at(id)?;
        if self.editing == Some(id) {
            self.editing = None;
        }
        self.waiting.remove(at).map(|queued| queued.text)
    }

    /// Message `id`'s text, for the composer to edit while it keeps its place.
    pub fn edit(&mut self, id: u64) -> Option<String> {
        let at = self.at(id)?;
        self.editing = Some(id);
        Some(self.waiting[at].text.clone())
    }

    /// The edit is given up: the message stays as it was.
    pub fn give_up_edit(&mut self) {
        self.editing = None;
    }

    /// Drops message `id`. Whether it waited.
    pub fn drop_one(&mut self, id: u64) -> bool {
        self.take_back(id).is_some()
    }

    /// Moves message `id` one place, as far as an end. Its place now, from 0, if it moved.
    pub fn shift(&mut self, id: u64, way: Move) -> Option<usize> {
        let at = self.at(id)?;
        let to = match way {
            Move::Up => at.checked_sub(1),
            Move::Down => (at + 1 < self.waiting.len()).then_some(at + 1),
        }?;
        self.waiting.swap(at, to);
        Some(to)
    }

    fn at(&self, id: u64) -> Option<usize> {
        self.waiting.iter().position(|queued| queued.id == id)
    }
}

#[cfg(test)]
mod tests;
