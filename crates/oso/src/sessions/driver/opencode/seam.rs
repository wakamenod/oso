//! Where a conversation that opencode sent again meets what a host's log says of it (ADR 0341, step 7.4), so that
//! no turn shows twice.
//!
//! Must not depend on: threads, files, processes or the UI; it is given events, and gives events.
//!
//! - The log and the live lines own every turn from the log's first one on; what was loaded shows only what is
//!   before that.
//! - They meet at the first message or call that both have, by its id, and before that at the person's message that
//!   began its turn, as opencode gives that no id.
//! - With no id of both, they meet at the last thing loaded, if that is the person's message that the log starts
//!   with: its turn had said nothing yet.
//! - Otherwise nothing is known, and nothing loaded shows: never a guess. Only where the log held nothing of the
//!   conversation as the load started is all of it earlier.
//! - `Debug` gives counts only: what a conversation says is never logged.

use std::collections::HashSet;
use std::fmt;

use super::reader::lanes::MADE_UP;
use super::reader::loading::Loaded;
use crate::sessions::driver::event::{Block, Event};

/// What the log and the live lines hold of the conversation.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Seam {
    /// The ids of its messages and calls.
    ids: HashSet<String>,
    /// The person's first message there.
    first: Option<String>,
    /// Whether it held none of the conversation as the load started.
    empty: bool,
}

impl fmt::Debug for Seam {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Seam({} ids, empty: {})", self.ids.len(), self.empty)
    }
}

impl Seam {
    /// Takes what `event`, of the log or live, says.
    pub fn take(&mut self, event: &Event) {
        match event {
            Event::Wrote(text) if self.first.is_none() => self.first = Some(text.clone()),
            Event::Message(message) if message.parent.is_none() => {
                self.ids.extend(ids(event).map(str::to_owned));
            }
            // One under way is whole only once it is over; the load has what came of it.
            Event::Partial(partial) if partial.parent.is_none() => {
                self.ids
                    .extend(given(&partial.message_id).map(str::to_owned));
            }
            _ => {}
        }
    }

    /// The load starts now: whether all of it is earlier is known from what was taken until here.
    pub fn load_starts(&mut self) {
        self.empty = self.ids.is_empty() && self.first.is_none();
    }

    /// Leaves of `loaded` what is before the log's first turn; `None` if where that is cannot be told.
    pub fn before(&self, mut loaded: Loaded) -> Option<Loaded> {
        let events = &loaded.events;
        let both = events
            .iter()
            .position(|event| ids(event).any(|id| self.ids.contains(id)));
        let at = match both {
            Some(both) => self.turn_of(events, both),
            None if (events.last()).is_some_and(|last| self.is_first(last)) => events.len() - 1,
            None if self.empty => events.len(),
            None => return None,
        };
        loaded.events.truncate(at);
        Some(loaded)
    }

    /// Where the turn of `events[at]` starts: at the message of the person's before it, or, of more with nothing
    /// between them, at the one that the log starts with.
    fn turn_of(&self, events: &[Event], at: usize) -> usize {
        let Some(nearest) = events[..at]
            .iter()
            .rposition(|event| prompt(event).is_some())
        else {
            // It began before what was loaded.
            return 0;
        };
        (0..=nearest)
            .rev()
            .take_while(|at| prompt(&events[*at]).is_some())
            .find(|at| self.is_first(&events[*at]))
            .unwrap_or(nearest)
    }

    fn is_first(&self, event: &Event) -> bool {
        self.first.is_some() && prompt(event) == self.first.as_deref()
    }
}

/// The text of `event`, if it is a message of the person's.
fn prompt(event: &Event) -> Option<&str> {
    match event {
        Event::User { message, .. } => message.text.as_deref(),
        _ => None,
    }
}

/// The ids that `event` gives its message and its calls.
fn ids(event: &Event) -> impl Iterator<Item = &str> {
    let message = match event {
        Event::Message(message) => Some(message),
        _ => None,
    };
    let calls = message.into_iter().flat_map(|message| &message.blocks);
    let calls = calls.filter_map(|block| match block {
        Block::ToolUse { call, .. } => Some(call.id.as_str()),
        _ => None,
    });
    let own = message.map(|message| message.id.as_str());
    own.into_iter().chain(calls).filter_map(given)
}

/// `id`, if opencode gave it: one that the reader made up is not the same message's elsewhere.
fn given(id: &str) -> Option<&str> {
    (!id.is_empty() && !id.starts_with(MADE_UP)).then_some(id)
}

#[cfg(test)]
mod tests;
