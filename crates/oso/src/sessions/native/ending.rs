//! What a native session's turn end says for a wake (ADR 0302, step 2a): how it ended, how long
//! it took, what that turn alone cost, and to whom it sent a `SendMessage` that went. Read from
//! the session's own stream, so that no other session can claim it. What a turn alone cost is
//! worked out here for its row too ([`Spent`]).
//!
//! Must not depend on: threads, the UI or the app; the caller gives each event before the rows
//! take it.
//!
//! - A turn the person interrupted, as each `aborted` end is, and a local command's, such as
//!   `/model`, is no end a wake tells of.
//! - The CLI's `total_cost_usd` counts the session's earlier turns and processes; a turn's own
//!   cost is the difference from the result before, and unknown with none before it.
//! - Only the session's own calls count, never a subagent's; at most [`MAX_SENDS`] a turn.

#[cfg(test)]
mod tests;

use std::time::Duration;

use super::when::When;
use crate::sessions::driver::event::Block;
use crate::sessions::driver::event::Event;
use crate::sessions::driver::event::turn::TurnEnded;
use crate::sessions::wake::{Failure, State};

/// The most `SendMessage` calls one turn keeps.
pub const MAX_SENDS: usize = 32;

/// A turn's end, as a wake tells it.
#[derive(Debug, Clone, PartialEq)]
pub struct TurnEnd {
    pub state: State,
    pub took: Option<Duration>,
    pub cost_usd: Option<f64>,
    /// The names its `SendMessage` calls that went were addressed to.
    pub sent_to: Vec<String>,
}

impl TurnEnd {
    /// The one end told for this and `next`, the turn that went on with its work.
    pub fn joined(mut self, next: Self) -> Self {
        let sum = |a: Option<Duration>, b: Option<Duration>| Some(a? + b?);
        self.sent_to.extend(next.sent_to);
        self.sent_to.truncate(MAX_SENDS);
        Self {
            state: next.state,
            took: sum(self.took, next.took),
            cost_usd: (self.cost_usd.zip(next.cost_usd)).map(|(a, b)| a + b),
            sent_to: self.sent_to,
        }
    }
}

/// A turn's end as its row keeps it: its result, and what the turn alone cost, where that is known.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ended {
    pub result: TurnEnded,
    /// It was a command's that the backend ran itself, such as `/model`: no turn of the agent's.
    pub command: bool,
    pub cost_usd: Option<f64>,
    /// When it ended, by the local clock, where its row is to say it.
    pub when: Option<When>,
    /// Its row says how long it took and when it ended: nothing else does, as its line does where
    /// it folded to one, or the row above the composer until the next message (ADR 0327).
    pub says_time: bool,
}

/// What a session cost so far, by its last `result` that said so: none while that is not known.
#[derive(Debug, Default)]
pub struct Spent(Option<f64>);

impl Spent {
    /// A new conversation's: nothing yet.
    pub fn nothing() -> Self {
        Self(Some(0.0))
    }

    /// What the turn that `result` ends cost alone: the difference from the total before it, and
    /// none with no total before it, or with one that went back, as another conversation's.
    pub fn turn(&mut self, result: &TurnEnded) -> Option<f64> {
        let now = (result.cost_usd).filter(|cost| cost.is_finite() && *cost >= 0.0)?;
        let before = self.0.replace(now)?;
        (now >= before).then_some(now - before)
    }
}

/// One session's turn, as it goes.
#[derive(Debug, Default)]
pub struct TurnWatch {
    spent: Spent,
    /// This turn's `SendMessage` calls not yet answered: their ids and addressees.
    calls: Vec<(String, String)>,
    sent_to: Vec<String>,
}

impl TurnWatch {
    /// Takes `event`; a turn's end that a wake tells of, at its `result`.
    pub fn event(&mut self, event: &Event) -> Option<TurnEnd> {
        match event {
            Event::Message(message) if message.parent.is_none() => {
                for block in &message.blocks {
                    if let Block::ToolUse { call, input } = block
                        && let Some(to) = &input.to
                        && self.calls.len() < MAX_SENDS
                    {
                        self.calls.push((call.id.clone(), to.clone()));
                    }
                }
                None
            }
            Event::User { message, .. } if message.parent.is_none() => {
                for result in &message.results {
                    let Some(at) =
                        (self.calls.iter()).position(|(id, _)| *id == result.tool_use_id)
                    else {
                        continue;
                    };
                    let (_, to) = self.calls.swap_remove(at);
                    if !result.error && self.sent_to.len() < MAX_SENDS {
                        self.sent_to.push(to);
                    }
                }
                None
            }
            Event::TurnEnded {
                turn: result,
                local,
            } => {
                let own = self.spent.turn(result);
                self.calls.clear();
                let sent_to = std::mem::take(&mut self.sent_to);
                if result.interrupted() || local.is_some() {
                    return None;
                }
                let state = match result.failed() {
                    true => State::Failed(Failure::ApiError),
                    false => State::TurnEnded,
                };
                Some(TurnEnd {
                    state,
                    took: result.millis.map(Duration::from_millis),
                    cost_usd: own,
                    sent_to,
                })
            }
            _ => None,
        }
    }
}
