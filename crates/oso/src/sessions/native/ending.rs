//! What a native session's turn end says for a wake (ADR 0302, step 2a): how it ended, how long
//! it took, what that turn alone cost, and to whom it sent a `SendMessage` that went. Read from
//! the session's own stream, so that no other session can claim it.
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

use super::turns;
use super::wire::{Block, Event};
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

/// One session's turn, as it goes.
#[derive(Debug, Default)]
pub struct TurnWatch {
    /// The cumulative cost the last result said.
    last_cost: Option<f64>,
    /// This turn's `SendMessage` calls not yet answered: their ids and addressees.
    calls: Vec<(String, String)>,
    sent_to: Vec<String>,
}

impl TurnWatch {
    /// Takes `event`; a turn's end that a wake tells of, at its `result`.
    pub fn event(&mut self, event: &Event) -> Option<TurnEnd> {
        match event {
            Event::Assistant(message) if message.parent.is_none() => {
                for block in &message.blocks {
                    if let Block::ToolUse { id, name, input } = block
                        && name == "SendMessage"
                        && let Some(to) = &input.kind
                        && self.calls.len() < MAX_SENDS
                    {
                        self.calls.push((id.clone(), to.clone()));
                    }
                }
                None
            }
            Event::User(message) if message.parent.is_none() => {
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
            Event::Result(result) => {
                let cost = result
                    .cost_usd
                    .filter(|cost| cost.is_finite() && *cost >= 0.0);
                let own = match (cost, self.last_cost) {
                    (Some(now), Some(before)) if now >= before => Some(now - before),
                    _ => None,
                };
                if cost.is_some() {
                    self.last_cost = cost;
                }
                self.calls.clear();
                let sent_to = std::mem::take(&mut self.sent_to);
                if turns::interrupted(result) || result.local_command.is_some() {
                    return None;
                }
                let state = match result.error {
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
