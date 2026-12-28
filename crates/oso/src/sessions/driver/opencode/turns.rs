//! The turns opencode starts itself, as when a task it left running is done (ADR 0341, section 10):
//! ACP says neither that one starts nor that it ends, so these come from what oso's plugin says and
//! from whether a prompt of oso's waits for its answer.
//!
//! Must not depend on: a clock, sockets, threads or the UI. The caller says when, and carries out
//! what [`Do`] says.
//!
//! - The answer to oso's prompt ends the turn that the prompt started. A turn that begins with no
//!   prompt open is opencode's own, and so is one that goes on [`LINGER`] after the answer.
//! - The plugin's word and the last text come on two ways, so a turn of its own is over only
//!   [`SETTLE`] after the last of the two.
//! - A turn that the plugin says is over, its prompt still with no answer after [`UNANSWERED`], is
//!   freed with a cancel. The end the plugin told is the one shown.
//! - The plugin's interrupt may only go to a turn with no prompt open: one that comes before opencode
//!   took the prompt can leave it with no answer for good.
//! - While another session of the process runs, a subagent's, or one ended less than [`LINGER`] ago,
//!   which may start a turn of the session's own, the session is not done.

#[cfg(test)]
mod tests;

use std::time::{Duration, Instant};

use super::plugin::lines::How;
use crate::sessions::driver::event;

/// How long the stream is quiet before a turn that the plugin says is over ends.
pub const SETTLE: Duration = Duration::from_millis(100);
/// How long what still runs may be the end of a turn that was answered, or its next turn's start may
/// take.
pub const LINGER: Duration = Duration::from_secs(1);
/// What opencode's error says that refuses a prompt because a turn runs: measured on 2.6.7 (ADR 0370).
const TURN_RUNS: &str = "already has an active ACP prompt";

/// Whether a turn that ended as `how` never began: opencode refused its prompt, unread, because another ran.
pub fn refused_for_a_turn(how: &event::turn::How) -> bool {
    matches!(how, event::turn::How::Failed { why: Some(why), .. } if why.contains(TURN_RUNS))
}

/// The name of prompt `number` as its turn's end has it: of one process its own, over the osos that write to it.
pub fn named(number: u64) -> String {
    format!("prompt-{number}")
}

/// How long a prompt may have no answer once its turn is over.
pub const UNANSWERED: Duration = Duration::from_secs(2);

/// What the caller does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Do {
    /// A turn of opencode's own runs.
    Began,
    /// It is over.
    Ended(How),
    /// The prompt's turn ended so, and has no answer: cancel it.
    Free(How),
}

/// What is known when it is looked at.
#[derive(Clone, Copy, Debug)]
pub struct Seen {
    /// A prompt of oso's waits for its answer.
    pub prompted: bool,
    /// The plugin says that a turn of the session runs.
    pub runs: bool,
    /// It says that one of another session of the process does.
    pub others: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum State {
    /// Nothing runs but the turn of an open prompt.
    #[default]
    Quiet,
    /// The prompt was answered, and a turn still runs: until then it may be the same.
    Lingers(Instant),
    /// A turn of opencode's own.
    Own,
    /// One the plugin says is over, which it is by then.
    Ending(How, Instant),
    /// The plugin says that the prompt's turn is over: it has its answer by then, or is freed.
    Unanswered(How, Instant),
}

/// The turns of one session's process.
#[derive(Debug, Default)]
pub struct Turns {
    state: State,
    /// Since when no other session of the process runs, where one did.
    others: Others,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Others {
    #[default]
    Quiet,
    Run,
    /// The last ended then.
    Ended(Instant),
}

impl Turns {
    /// The turns of a process taken over, a turn of opencode's `own` under way there as the oso before had
    /// it: the plugin's next first line says whether it still is.
    #[cfg(any(unix, test))]
    pub fn taken_over(own: bool) -> Self {
        Self {
            state: if own { State::Own } else { State::Quiet },
            ..Self::default()
        }
    }

    /// The plugin says that a turn of the session began, a prompt open or not (`prompted`).
    pub fn started(&mut self, prompted: bool) -> Vec<Do> {
        let before = std::mem::replace(
            &mut self.state,
            match prompted {
                true => State::Quiet,
                false => State::Own,
            },
        );
        let mut then = match before {
            State::Ending(how, _) => vec![Do::Ended(how)],
            _ => Vec::new(),
        };
        if before == State::Own {
            // It said so twice; or the prompt's own turn takes over from it.
            return match prompted {
                true => vec![Do::Ended(How::Unsaid)],
                false => Vec::new(),
            };
        }
        if !prompted {
            then.push(Do::Began);
        }
        then
    }

    /// The plugin says that the session's turn is over, and `how`, a prompt open or not.
    pub fn ended(&mut self, how: How, prompted: bool, now: Instant) {
        self.state = match self.state {
            State::Own => State::Ending(how, now + SETTLE),
            State::Quiet if prompted => State::Unanswered(how, now + UNANSWERED),
            State::Lingers(_) => State::Quiet,
            state => state,
        };
    }

    /// The plugin says how a turn ended that it only said was over.
    pub fn said(&mut self, how: How) {
        if let State::Ending(ended, _) | State::Unanswered(ended, _) = &mut self.state {
            *ended = how;
        }
    }

    /// The stream said something at `now`.
    pub fn heard(&mut self, now: Instant) {
        if let State::Ending(_, by) = &mut self.state {
            *by = now + SETTLE;
        }
    }

    /// What is due at `now`, as `seen` has it.
    pub fn due(&mut self, seen: Seen, now: Instant) -> Option<Do> {
        self.others = match (self.others, seen.others) {
            (_, true) => Others::Run,
            (Others::Run, false) => Others::Ended(now),
            (Others::Ended(at), false) if now >= at + LINGER => Others::Quiet,
            (others, false) => others,
        };
        let (state, then) = match self.state {
            State::Ending(how, by) if now >= by => (State::Quiet, Some(Do::Ended(how))),
            State::Unanswered(how, by) if seen.prompted && now >= by => {
                (State::Quiet, Some(Do::Free(how)))
            }
            State::Unanswered(..) if !seen.prompted => (State::Quiet, None),
            State::Quiet if seen.runs && !seen.prompted => (State::Lingers(now + LINGER), None),
            State::Lingers(_) if seen.prompted || !seen.runs => (State::Quiet, None),
            State::Lingers(by) if now >= by => (State::Own, Some(Do::Began)),
            state => (state, None),
        };
        self.state = state;
        then
    }

    /// When [`Turns::due`] may say something with nothing heard.
    pub fn deadline(&self) -> Option<Instant> {
        let state = match self.state {
            State::Quiet | State::Own => None,
            State::Lingers(by) | State::Ending(_, by) | State::Unanswered(_, by) => Some(by),
        };
        let others = match self.others {
            Others::Ended(at) => Some(at + LINGER),
            Others::Quiet | Others::Run => None,
        };
        state.into_iter().chain(others).min()
    }

    /// Whether the plugin's interrupt is the one for the turn under way, a prompt open or not.
    pub fn by_plugin(&self, prompted: bool) -> bool {
        self.state == State::Own && !prompted
    }

    /// Whether a turn's end is not the session's: something of its process still runs, or may start
    /// again in a moment.
    pub fn goes_on(&self) -> bool {
        self.others != Others::Quiet || !matches!(self.state, State::Quiet | State::Unanswered(..))
    }
}
