//! What reads and writes the lines of one running process (ADR 0341, step 6.1): for Claude,
//! which remembers nothing between them, its [`Driver`]; for opencode, the one [`Reader`] that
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

use super::Driver;
use super::acp;
use super::acp::connection::Sent;
use super::acp::{handshake, prompt};
use super::event::Event;
use super::event::ask::{Reply, With};
use super::opencode::lines;
use super::opencode::reader::{Gave, Reader, Told};
use super::request::Request;

/// What reads and writes one process's lines. A clone is of the same process.
#[derive(Clone, Debug)]
pub enum Talk {
    Claude,
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "opencode's sessions start in ADR 0341's step 6.6")
    )]
    Opencode(Arc<Mutex<Reader>>),
}

/// What is remembered can no longer be trusted: a thread panicked while it changed it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Broken;

impl From<Driver> for Talk {
    fn from(driver: Driver) -> Self {
        match driver {
            Driver::Claude => Self::Claude,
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
    pub fn plain(&self) -> Option<Driver> {
        match self {
            Self::Claude => Some(Driver::Claude),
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
    pub fn read(&self, line: &[u8], mut each: impl FnMut(Event)) -> Result<Vec<String>, Broken> {
        match self {
            Self::Claude => {
                each(Driver::Claude.parse(line));
                Ok(Vec::new())
            }
            Self::Opencode(reader) => {
                let line = acp::parse(line);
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
            Self::Claude => Some(Driver::Claude.first()),
            Self::Opencode(reader) => {
                let version = env!("CARGO_PKG_VERSION");
                let line = |id| handshake::initialize(id, version, Some(&lines::offered()));
                Some(lock(reader)?.send(Sent::Initialize, line)?.1)
            }
        }
    }

    /// The line of the person's message `text`, ending in `\n`; `None` when the agent can take none
    /// now, as while opencode has no conversation yet or still answers the last one.
    pub fn message(&self, text: &str) -> Option<String> {
        match self {
            Self::Claude => Some(Driver::Claude.message(text)),
            Self::Opencode(reader) => {
                let mut reader = lock(reader)?;
                let session = reader.session()?.to_owned();
                let line = |id| prompt::prompt(id, &session, text);
                Some(reader.send(Sent::Prompt, line)?.1)
            }
        }
    }

    /// The lines of oso's request `request`, with id `id` where the driver numbers by it, each
    /// ending in `\n`; `None` for one the agent does not have.
    pub fn request(&self, id: u64, request: Request) -> Option<String> {
        let reader = match self {
            Self::Claude => return Some(Driver::Claude.request(id, request)),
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
            | Request::SetPermissionMode(_)
            | Request::RemoteControl
            | Request::SideQuestion => None,
        }
    }

    /// The line that answers the agent's request `request_id` with `reply`, ending in `\n`: an
    /// allow is what lets a call run. `None` when that request is no longer open. An allow that
    /// opencode's request cannot be given as it was asked refuses it.
    pub fn answer(&self, request_id: &str, reply: Reply) -> Option<String> {
        match self {
            Self::Claude => Some(Driver::Claude.answer(request_id, reply)),
            Self::Opencode(reader) => {
                let mut reader = lock(reader)?;
                let allowed = match reply {
                    Reply::Allow {
                        with: With::Nothing,
                        ..
                    } => reader.allow(request_id),
                    Reply::Allow { .. } | Reply::Deny(_) | Reply::Refuse(_) => None,
                };
                allowed.or_else(|| reader.reject(request_id))
            }
        }
    }
}
