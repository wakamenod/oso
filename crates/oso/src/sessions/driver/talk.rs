//! What reads and writes the lines of one running process (ADR 0341, step 6.1): for Claude,
//! which remembers nothing between them, its [`Lines`]; for opencode, the one [`Reader`] that
//! remembers what was asked, shared by the thread that reads and those that send.
//!
//! Must not depend on: `app`, `dispatch`, threads or the UI; it writes nothing, but gives the
//! lines to write.
//!
//! - The reader's lock is held to change what is remembered, and for nothing else: a line is
//!   parsed before it is taken, and nothing is written, sent or locked while it is held. So a
//!   send from the UI thread never waits for a long line's parse.
//! - A panic while it was held may have left the reader half changed, for example with a request
//!   open that was already answered. So a poisoned lock is not taken again: a line read is
//!   [`Broken`], nothing more is written, and the stream ends at the next line or send.

#[cfg(test)]
mod tests;

use std::sync::{Arc, Mutex, MutexGuard};

use super::Lines;
use super::acp;
use super::acp::connection::Sent;
use super::acp::handshake;
use super::event::Event;
use super::event::ask::{Reply, With};
use super::event::options::Of;
use super::opencode::lines;
use super::opencode::plugin::lines::How;
use super::opencode::reader::{Gave, Reader, Told};
use super::request::Request;

/// What reads and writes one process's lines. A clone is of the same process.
#[derive(Clone, Debug)]
pub enum Talk {
    Claude,
    Opencode(Arc<Mutex<Reader>>),
}

/// What is remembered can no longer be trusted: a thread panicked while it changed it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Broken;

impl From<Lines> for Talk {
    fn from(driver: Lines) -> Self {
        match driver {
            Lines::Claude => Self::Claude,
        }
    }
}

/// The reader, unless a panic left it half changed.
fn lock(reader: &Mutex<Reader>) -> Option<MutexGuard<'_, Reader>> {
    reader.lock().ok()
}

impl Talk {
    /// The driver, where it remembers nothing: Claude's. Only its lines are kept for the oso that
    /// takes the session over (ADR 0341, step 7), and only it has requests of its own to make.
    pub fn plain(&self) -> Option<Lines> {
        match self {
            Self::Claude => Some(Lines::Claude),
            Self::Opencode(_) => None,
        }
    }

    /// Whether what is remembered broke: no line is read or made any more.
    pub fn broken(&self) -> bool {
        match self {
            Self::Claude => false,
            Self::Opencode(reader) => reader.is_poisoned(),
        }
    }

    /// Reads `line`, one of the agent's without its `\n`: gives `each` what it says, in order, and
    /// returns the lines to write back.
    pub fn read(&self, line: &[u8], each: impl FnMut(Event)) -> Result<Vec<String>, Broken> {
        self.read_noting(line, |_| (), each)
    }

    /// As [`Talk::read`], giving `note` the line of opencode's as it was parsed, before it is taken.
    pub fn read_noting(
        &self,
        line: &[u8],
        note: impl FnOnce(&acp::Line),
        mut each: impl FnMut(Event),
    ) -> Result<Vec<String>, Broken> {
        match self {
            Self::Claude => {
                each(Lines::Claude.parse(line));
                Ok(Vec::new())
            }
            Self::Opencode(reader) => {
                let line = acp::parse(line);
                note(&line);
                let Gave { told, reply } = lock(reader).ok_or(Broken)?.take(line);
                for told in told {
                    each(match told {
                        Told::Event(event) => event,
                        Told::Own(own) => Event::Opencode(Box::new(own)),
                    });
                }
                Ok(reply)
            }
        }
    }

    /// The line written first, as the process starts, ending in `\n`.
    pub fn first(&self) -> Option<String> {
        match self {
            Self::Claude => Some(Lines::Claude.first()),
            Self::Opencode(reader) => {
                let version = env!("CARGO_PKG_VERSION");
                let line = |id| handshake::initialize(id, version, Some(&lines::offered()));
                Some(lock(reader)?.send(Sent::Initialize, line)?.1)
            }
        }
    }

    /// The line of the person's message `text`, ending in `\n`; `None` when the agent can take none
    /// now, as while opencode starts, its plugin's word does not stand, or it answers the last one.
    pub fn message(&self, text: &str) -> Option<String> {
        match self {
            Self::Claude => Some(Lines::Claude.message(text)),
            Self::Opencode(reader) => lock(reader)?.message(text),
        }
    }

    /// The name of the last message's prompt, by which events say what became of it: opencode's alone have one.
    pub fn last_prompt(&self) -> Option<String> {
        match self {
            Self::Claude => None,
            Self::Opencode(reader) => lock(reader)?.last_prompt(),
        }
    }

    /// The line of the person's message `text` for the turn under way, ending in `\n`, and the id by which
    /// events say what became of it: `id`'s for Claude, the reader's own for opencode. `None` when the
    /// agent takes none then, or there is no id.
    pub fn steer(
        &self,
        text: &str,
        id: impl FnOnce() -> Option<String>,
    ) -> Option<(String, String)> {
        match self {
            Self::Claude => {
                let id = id()?;
                Some((Lines::Claude.steer(text, &id), id))
            }
            Self::Opencode(reader) => lock(reader)?.steer(text),
        }
    }

    /// Whether opencode says that it takes a message into a turn; Claude's `native::steering` knows of it.
    pub fn steers(&self) -> bool {
        match self {
            Self::Claude => false,
            Self::Opencode(reader) => lock(reader).is_some_and(|reader| reader.steers()),
        }
    }

    /// The line that has opencode read what joined a turn that ended before it was read; `None` unless that is
    /// certain, and once for each message.
    pub fn read_on(&self) -> Option<String> {
        match self {
            Self::Claude => None,
            Self::Opencode(reader) => lock(reader)?.read_on(),
        }
    }

    /// Whether a prompt of oso's to opencode waits for its answer, which ends the turn.
    pub fn prompted(&self) -> bool {
        match self {
            Self::Claude => false,
            Self::Opencode(reader) => lock(reader).is_some_and(|reader| reader.prompted()),
        }
    }

    /// Whether it takes messages at all, whatever turn is under way: opencode does once its session
    /// is open and its plugin's word stands.
    pub fn takes_messages(&self) -> bool {
        match self {
            Self::Claude => true,
            Self::Opencode(reader) => lock(reader).is_some_and(|reader| reader.takes_messages()),
        }
    }

    /// Notes whether the word of opencode's plugin stands: the line of the first message, if it goes
    /// now.
    pub fn word(&self, stands: bool) -> Option<String> {
        match self {
            Self::Claude => None,
            Self::Opencode(reader) => lock(reader)?.word(stands),
        }
    }

    /// The line that asks opencode for a session once more, if its last answer was to wait.
    pub fn again(&self) -> Option<String> {
        match self {
            Self::Claude => None,
            Self::Opencode(reader) => lock(reader)?.again(),
        }
    }

    /// What the end of a turn that opencode started itself gives, which its plugin says ended as `how`,
    /// `cut` if oso interrupted it.
    pub fn over(&self, how: How, cut: bool) -> Vec<Event> {
        match self {
            Self::Claude => Vec::new(),
            Self::Opencode(reader) => {
                lock(reader).map_or_else(Vec::new, |mut reader| reader.over(how, cut))
            }
        }
    }

    /// The lines that have opencode answer a prompt whose turn is over, and ended as `how` says.
    pub fn free(&self, how: How) -> Option<String> {
        match self {
            Self::Claude => None,
            Self::Opencode(reader) => {
                let lines = lock(reader)?.free(how);
                (!lines.is_empty()).then(|| lines.concat())
            }
        }
    }

    /// The lines of oso's request `request`, with id `id` where the driver numbers by it, each
    /// ending in `\n`; `None` for one the agent does not have.
    pub fn request(&self, id: u64, request: Request) -> Option<String> {
        let reader = match self {
            Self::Claude => return Some(Lines::Claude.request(id, request)),
            Self::Opencode(reader) => reader,
        };
        match request {
            Request::Initialize => self.first(),
            Request::Interrupt => {
                let lines = lock(reader)?.cancel();
                (!lines.is_empty()).then(|| lines.concat())
            }
            Request::GetUsage
            | Request::UsageReport { .. }
            | Request::InterruptAndDrop
            | Request::SetPermissionMode(_)
            | Request::RemoteControl
            | Request::SideQuestion => None,
        }
    }

    /// The line that sets `of` to `value`, one that opencode listed; `None` for another, or while the last
    /// set waits. Claude Code is set by the messages `/model` and `/effort`.
    pub fn set(&self, of: Of, value: &str) -> Option<String> {
        match self {
            Self::Claude => None,
            Self::Opencode(reader) => lock(reader)?.set(of, value),
        }
    }

    /// Whether a set waits for its answer.
    pub fn setting(&self) -> bool {
        match self {
            Self::Claude => false,
            Self::Opencode(reader) => lock(reader).is_some_and(|reader| reader.setting()),
        }
    }

    /// The line that answers the agent's request `request_id` with `reply`, ending in `\n`: an
    /// allow is what lets a call run. `None` when that request is no longer open. An allow that
    /// opencode's request cannot be given as it was asked refuses it.
    pub fn answer(&self, request_id: &str, reply: Reply) -> Option<String> {
        match self {
            Self::Claude => Some(Lines::Claude.answer(request_id, reply)),
            Self::Opencode(reader) => {
                let mut reader = lock(reader)?;
                let allowed = match reply {
                    Reply::Allow {
                        with: With::Nothing,
                        ..
                    } => reader.allow(request_id),
                    Reply::Allow {
                        with: With::Answers(answers),
                        ..
                    } => reader.accept(request_id, &answers),
                    Reply::Allow { .. } | Reply::Deny(_) | Reply::Refuse(_) => None,
                };
                allowed.or_else(|| reader.reject(request_id))
            }
        }
    }
}
