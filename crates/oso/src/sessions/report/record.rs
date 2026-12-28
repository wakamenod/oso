//! The commands a worker ran, as its session's events told them, and oso's word on those its report names
//! (ADR 0352, sections 4 and 4a).
//!
//! Must not depend on: files, git, threads, the channel, the UI or the app; a value fed with events.
//!
//! - **It holds no output,** no title and nothing the agent said: a call's command, how it ended, and that a
//!   tool edited a file.
//! - What it lost it says, in a count or as a gap. `not found` is never said of a record that lost something,
//!   as that would call an honest worker a liar.
//! - A command matches only one whose whole text is the same, but for the space around it.

mod kept;
mod past;
mod told;

use std::collections::VecDeque;

use super::reply::{self, Checked, From, Mark, Ran, Text};
use super::{Claim, Outcome};
use crate::sessions::driver::event::call::{Called, Kind, ToolInput, ToolResult};
use crate::sessions::driver::event::command::{Command, End, MAX_KEPT};
use crate::sessions::driver::event::incoming::Incoming;
use crate::sessions::driver::event::session::Over;
use crate::sessions::driver::event::{Block, Event, Message};
pub use kept::{end, end_of, within};
pub use past::Again;
pub use told::{MAX_DIRECTORY, MAX_ID, Told, What};

/// The most commands kept.
pub const MAX_COMMANDS: usize = 512;
/// The most edits that began and have not ended, and the most that ended whose ids are kept.
const MAX_EDITS: usize = 256;
/// The most commands of one answer, and the most bytes of them as JSON.
pub const MAX_ANSWER: usize = 100;
pub const MAX_ANSWER_BYTES: usize = 64 << 10;
/// The most of a command's text one answer gives, in bytes.
pub const MAX_GIVEN: usize = 1024;

/// A worker's commands, the oldest first. A conversation loaded again starts a new one, as what was heard
/// before is in it.
#[derive(Debug)]
pub struct Record {
    from: From,
    /// The session's directory.
    home: String,
    /// It does not go back to the session's start, or lost something since.
    gap: bool,
    commands: VecDeque<Entry>,
    /// How many commands came in all: the last one's number.
    count: u64,
    /// The ids of the calls that edit and have not ended, the oldest first.
    edits: VecDeque<String>,
    /// The ids of the last that ended: one told again, as by a host after a restart, is no new edit.
    edits_done: VecDeque<String>,
    /// How many commands had begun when a tool last edited a file.
    edited: Option<u64>,
    /// When a tool last edited a file, by its hook's clock.
    edited_at: Option<u64>,
    /// Whether a hook told anything. None may ever: the person's settings can turn hooks off.
    heard: bool,
}

/// A command of the record.
#[derive(Debug)]
struct Entry {
    number: u64,
    call: String,
    command: Command,
    by_subagent: bool,
    /// None until its result came.
    end: Option<End>,
    /// Its end was an error, as its backend's reader has it: a search that ended with 1 was not.
    error: bool,
    /// When it began, by its hook's clock; 0 from a stream, which is in order.
    at: u64,
}

/// Of a session that oso heard nothing of.
impl Default for Record {
    fn default() -> Self {
        Self::new(From::Hooks, String::new(), false)
    }
}

impl Record {
    /// An empty one of a session in the directory `home`; `whole` if it starts as the session does.
    pub fn new(from: From, home: String, whole: bool) -> Self {
        Self {
            from,
            home,
            gap: !whole,
            commands: VecDeque::new(),
            count: 0,
            edits: VecDeque::new(),
            edits_done: VecDeque::new(),
            edited: None,
            edited_at: None,
            heard: false,
        }
    }

    /// Something was lost, as after a restart.
    pub fn lost(&mut self) {
        self.gap = true;
    }

    /// Keeps what `event` says of commands and edits.
    pub fn hear(&mut self, event: &Event) {
        match event {
            Event::Message(message) => self.message(message),
            Event::Denied(refused) => self.refused(&refused.tool_use_id),
            Event::User { message, .. } => self.results(message),
            Event::Child(child) => {
                if let (Some(call), Some(over)) = (&child.call, child.over) {
                    self.ended_behind(call, over);
                }
            }
            _ => {}
        }
    }

    fn message(&mut self, message: &Message) {
        for block in &message.blocks {
            if let Block::ToolUse { call, input } = block {
                self.began(call, input, message.parent.is_some());
            }
        }
    }

    fn results(&mut self, message: &Incoming) {
        for result in &message.results {
            self.ended(result);
        }
    }

    fn began(&mut self, call: &Called, input: &ToolInput, by_subagent: bool) {
        match (&input.command, call.kind) {
            (Some(command), _) => {
                // One that comes twice is one command.
                if self.find(&call.id).is_some() {
                    return;
                }
                if self.commands.len() >= MAX_COMMANDS {
                    self.commands.pop_front();
                }
                self.count += 1;
                self.commands.push_back(Entry {
                    number: self.count,
                    call: call.id.clone(),
                    command: Command::clone(command),
                    by_subagent,
                    end: None,
                    error: false,
                    at: 0,
                });
            }
            // Its input was too long to read, so what it ran is not known.
            (None, Kind::Run) if input.cut => self.gap = true,
            (None, Kind::Edit)
                if !self.edits.contains(&call.id) && !self.edits_done.contains(&call.id) =>
            {
                if self.edits.len() >= MAX_EDITS {
                    // What becomes of the oldest is no longer heard: taken as done.
                    self.edits.pop_front();
                    self.edited = Some(self.count);
                }
                self.edits.push_back(call.id.clone());
            }
            _ => {}
        }
    }

    fn refused(&mut self, call: &str) {
        self.edits.retain(|edit| edit != call);
        if let Some(entry) = self.find(call) {
            entry.end = Some(End::Refused);
        }
    }

    fn ended(&mut self, result: &ToolResult) {
        if let Some(at) = (self.edits.iter()).position(|edit| *edit == result.tool_use_id) {
            if let Some(edit) = self.edits.remove(at) {
                if self.edits_done.len() >= MAX_EDITS {
                    self.edits_done.pop_front();
                }
                self.edits_done.push_back(edit);
            }
            // One that failed may have written a part.
            if result.end != End::Refused {
                self.edited = Some(self.count);
            }
        } else if let Some(entry) = self.find(&result.tool_use_id)
            && entry.end.is_none()
        {
            entry.end = Some(result.end.clone());
            entry.error = result.error;
        }
    }

    /// The task that `call` left in the background ended.
    fn ended_behind(&mut self, call: &str, over: Over) {
        if let Some(entry) = self.find(call)
            && matches!(entry.end, None | Some(End::NotKnown))
        {
            (entry.end, entry.error) = match over {
                Over::Done => (Some(End::NoError), false),
                Over::Failed => (Some(End::Error), true),
                Over::Other => (Some(End::NotKnown), false),
            };
        }
    }

    /// The command of `call`: most often one of the last.
    fn find(&mut self, call: &str) -> Option<&mut Entry> {
        (self.commands.iter_mut().rev()).find(|entry| entry.call == call)
    }

    /// The last command that `claim` names.
    fn named(&self, claim: &Claim) -> Option<&Entry> {
        let text = claim.command.trim();
        (self.commands.iter().rev())
            .find(|entry| entry.whole() && entry.command.text.trim() == text)
    }

    /// oso's word on each of `claims`, in their order.
    pub fn check(&self, claims: &[Claim]) -> Vec<Checked> {
        claims.iter().map(|claim| self.one(claim)).collect()
    }

    fn one(&self, claim: &Claim) -> Checked {
        let Some(entry) = self.named(claim) else {
            return Checked {
                mark: self.none(),
                differs: false,
                edited_after: false,
                by_subagent: false,
                directory: None,
            };
        };
        let end = self.end(entry);
        let known = !matches!(end, End::NotKnown | End::BeganNotKnown | End::Refused);
        let differs = match claim.outcome {
            Outcome::Passed => (known && entry.error) || end == End::Refused,
            Outcome::Failed => known && !entry.error,
            Outcome::Unknown => false,
        };
        Checked {
            differs,
            // One made while it ran counts, as what it read may be from before.
            edited_after: (self.edited.is_some_and(|edited| edited >= entry.number)
                || self.edited_at.is_some_and(|edited| edited >= entry.at))
                && end != End::Refused,
            by_subagent: entry.by_subagent,
            directory: self.elsewhere(entry),
            mark: Mark::Ran(end),
        }
    }

    /// What is said of a command that the record does not hold.
    fn none(&self) -> Mark {
        match self.from {
            _ if self.gap || self.gone() > 0 => Mark::NotCheckable,
            From::Stream => Mark::NotFound,
            From::Hooks if !self.heard => Mark::NotCheckable,
            From::Hooks => Mark::NotSeen,
        }
    }

    fn end(&self, entry: &Entry) -> End {
        entry.end.clone().unwrap_or(match self.from {
            From::Stream => End::NotKnown,
            From::Hooks => End::BeganNotKnown,
        })
    }

    /// How many commands came and are not kept.
    fn gone(&self) -> u64 {
        self.count - self.commands.len() as u64
    }

    /// Where `entry` ran, if that is known and not the session's directory.
    fn elsewhere(&self, entry: &Entry) -> Option<String> {
        (entry.command.directory.clone())
            .filter(|directory| directory.trim_end_matches('/') != self.home.trim_end_matches('/'))
    }

    /// The commands, the newest first, those before the number `before` if it is given; `claims` are the
    /// report's, whose commands say so.
    pub fn ran(&self, before: Option<u64>, claims: &[Claim]) -> Ran {
        let named: Vec<u64> = (claims.iter())
            .filter_map(|claim| self.named(claim).map(|entry| entry.number))
            .collect();
        let mut left = (self.commands.iter().rev())
            .filter(|entry| before.is_none_or(|before| entry.number < before))
            .peekable();
        let (mut commands, mut bytes) = (Vec::new(), 0);
        while let Some(entry) = left.peek() {
            let command = self.given(entry, named.contains(&entry.number));
            // With the comma after it.
            bytes += reply::command(&command).to_string().len() + 1;
            if commands.len() == MAX_ANSWER || (bytes > MAX_ANSWER_BYTES && !commands.is_empty()) {
                break;
            }
            commands.push(command);
            left.next();
        }
        Ran {
            from: self.from,
            gap: self.gap,
            earlier_not_kept: self.gone(),
            withheld: (commands.iter())
                .filter(|command| command.text == Text::MayHoldSecret)
                .count(),
            more: left.peek().is_some(),
            commands,
        }
    }

    fn given(&self, entry: &Entry, named: bool) -> reply::Command {
        let Command { text, bytes, .. } = &entry.command;
        let given = &text[..text.floor_char_boundary(MAX_GIVEN)];
        reply::Command {
            number: entry.number,
            text: if entry.command.may_hold_secret {
                Text::MayHoldSecret
            } else {
                Text::Given {
                    text: given.to_owned(),
                    whole: (given.len() < *bytes).then_some(*bytes),
                }
            },
            end: self.end(entry),
            named,
            by_subagent: entry.by_subagent,
            directory: self.elsewhere(entry),
        }
    }
}

impl Entry {
    /// Whether its text was kept whole.
    fn whole(&self) -> bool {
        self.command.bytes <= MAX_KEPT
    }
}

#[cfg(test)]
mod tests;
