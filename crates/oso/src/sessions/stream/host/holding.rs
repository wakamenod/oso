//! Which lines of an opencode session its host's log pins, so that the next oso can make the reader again
//! (ADR 0341, step 7.4; `opencode::reader::again`).
//!
//! Must not depend on: `app`, threads or the connection; a value the reader owns.
//!
//! - Pinned: `initialize` and the last request that opened the session, each with its answer; the last
//!   options, with the set they answer if it was one; a set that waits; the last list of commands; the last
//!   prompt, its cancel and its answer; the last message sent into a turn, and once it joined its answer, until
//!   the session writes a new message, which has read it; each request of opencode's that waits; and that a subagent runs, for at
//!   most [`MAX_CHILDREN`]. Together they are fewer than the host pins.
//! - The log's floor is at the last prompt. That alone does not keep the prompt: a turn that fills the log
//!   loses its first lines, as a gap. Its answer is held with it, as a prompt whose answer a gap took would
//!   seem to wait for good.
//! - **An empty prompt is not pinned, and moves no floor:** it is of the last prompt's turn. If a gap takes it, its
//!   number is given to no other request (`acp::connection::PICKED`), so its answer is of nothing, and what its
//!   turn says is read as of a turn that opencode started itself.
//! - Of more messages that joined unread, only the last is pinned. A gap may take the others, and then the next
//!   oso does not show them; opencode has them.

use crate::sessions::driver::acp::connection::{MAX_OPEN, Sent};
use crate::sessions::driver::acp::update::Update;
use crate::sessions::driver::acp::written::{Written, written};
use crate::sessions::driver::acp::{Id, Line};
use crate::sessions::driver::opencode::lines::{
    CHILD_UPDATE, ChildEvent, ChildStatus, Steered, child_update, steered,
};

/// The most running subagents pinned.
const MAX_CHILDREN: usize = 16;

/// The most lines held at once.
///
/// Two of the greeting, two of the opening, two of the options, the set that waits, the commands, three of the
/// prompt, and two of a message sent into a turn.
const MAX_HELD: usize = 13 + MAX_OPEN + MAX_CHILDREN;

// A new line is pinned before an old one is let go, and the host refuses a pin too many.
const _: () = assert!(MAX_HELD < oso_session_host::limits::MAX_PINS);

/// A request of oso's and its answer.
#[derive(Debug, Default)]
struct Asked {
    number: u64,
    line: Option<u64>,
    answer: Option<u64>,
}

impl Asked {
    fn at(number: u64, seq: u64) -> Self {
        Self {
            number,
            line: Some(seq),
            answer: None,
        }
    }

    fn waits(&self) -> bool {
        self.line.is_some() && self.answer.is_none()
    }
}

/// The numbers of the lines held.
#[derive(Debug, Default)]
pub(super) struct Holding {
    greeting: Asked,
    opening: Asked,
    /// The last options, and the set they answer: an answer without its request says nothing.
    options: [Option<u64>; 2],
    /// The set that waits. One does at a time.
    set: Asked,
    commands: Option<u64>,
    asks: Vec<(Id, u64)>,
    children: Vec<(String, u64)>,
    prompt: Asked,
    /// The cancel of its turn.
    cancel: Option<u64>,
    /// The last message sent into a turn: until it was read, or no turn took it.
    steer: Asked,
    /// The session's message that came last.
    message: Option<String>,
    /// Where the log's floor is to be.
    floor: u64,
}

impl Holding {
    /// opencode wrote `line`, line `seq` of the log.
    pub(super) fn read(&mut self, seq: u64, line: &Line) {
        match line {
            Line::Ask(ask) => self.asks(&ask.id, seq),
            Line::Form(form) => self.asks(&form.id, seq),
            Line::Withdrawn(id) => self.asks.retain(|(open, _)| open != id),
            Line::Answer {
                id: Some(Id::Number(number)),
                outcome,
            } => {
                let number = u64::try_from(*number).ok();
                if self.set.waits() && Some(self.set.number) == number {
                    let set = std::mem::take(&mut self.set);
                    // One refused leaves the options before it.
                    if outcome.is_ok() {
                        self.options = [set.line, Some(seq)];
                    }
                }
                if self.steer.waits() && Some(self.steer.number) == number {
                    let joined = (outcome.as_ref()).is_ok_and(|it| steered(it) == Steered::Joined);
                    self.steer = match joined {
                        true => Asked {
                            answer: Some(seq),
                            ..std::mem::take(&mut self.steer)
                        },
                        false => Asked::default(),
                    };
                }
                self.answered(number, seq);
            }
            Line::Update(notice)
                if let Update::Reply(chunk) | Update::Thought(chunk) = &notice.update =>
            {
                if chunk.message.is_some() && chunk.message != self.message {
                    self.message.clone_from(&chunk.message);
                    if self.steer.answer.is_some() {
                        self.steer = Asked::default();
                    }
                }
            }
            Line::Update(notice) if matches!(notice.update, Update::Options(_)) => {
                self.options = [None, Some(seq)];
            }
            Line::Update(notice) if matches!(notice.update, Update::Commands(_)) => {
                self.commands = Some(seq);
            }
            Line::Other { method, params } if method == CHILD_UPDATE => {
                if let Some(child) = child_update(params)
                    && let ChildEvent::Status { status, .. } = child.event
                {
                    self.children.retain(|(known, _)| *known != child.child.id);
                    if status == ChildStatus::Running && self.children.len() < MAX_CHILDREN {
                        self.children.push((child.child.id, seq));
                    }
                }
            }
            _ => {}
        }
    }

    /// oso wrote `line`, line `seq` of the log.
    pub(super) fn wrote(&mut self, seq: u64, line: &[u8]) {
        match written(line) {
            Written::Open(opening) => self.opening = Asked::at(opening.number, seq),
            Written::Request { number, what, text } => match what {
                Sent::Initialize => self.greeting = Asked::at(number, seq),
                // An empty one, which goes on with the last one's turn.
                Sent::Prompt if text.is_none() => {}
                Sent::Prompt => {
                    self.prompt = Asked::at(number, seq);
                    self.cancel = None;
                    self.floor = seq;
                }
                Sent::Set => self.set = Asked::at(number, seq),
                Sent::Other if text.is_some() => self.steer = Asked::at(number, seq),
                Sent::Open | Sent::Other => {}
            },
            Written::Answer { id, .. } => self.asks.retain(|(open, _)| *open != id),
            Written::Cancel(_) => {
                if self.prompt.waits() {
                    self.cancel.get_or_insert(seq);
                }
            }
            Written::Other => {}
        }
    }

    fn answered(&mut self, number: Option<u64>, seq: u64) {
        for asked in [&mut self.greeting, &mut self.opening, &mut self.prompt] {
            if asked.waits() && Some(asked.number) == number {
                asked.answer = Some(seq);
            }
        }
        if self.opening.answer == Some(seq) && !self.prompt.waits() {
            // What a load sent is before it, and is not needed again.
            self.floor = seq;
        }
    }

    /// Request `id` is open. The reader answers one that has the id of an open one, and one too many.
    fn asks(&mut self, id: &Id, seq: u64) {
        if self.asks.len() < MAX_OPEN {
            self.asks.push((id.clone(), seq));
        }
    }

    /// The lines to pin, in order.
    pub(super) fn pins(&self) -> Vec<u64> {
        let mut pins: Vec<u64> = [&self.greeting, &self.opening, &self.prompt, &self.steer]
            .into_iter()
            .flat_map(|asked| [asked.line, asked.answer])
            .chain(self.options)
            .chain([self.set.line, self.commands, self.cancel])
            .flatten()
            .chain(self.asks.iter().map(|(_, seq)| *seq))
            .chain(self.children.iter().map(|(_, seq)| *seq))
            .collect();
        pins.sort_unstable();
        pins.dedup();
        pins
    }

    pub(super) fn floor(&self) -> u64 {
        self.floor
    }
}

#[cfg(test)]
mod tests;
