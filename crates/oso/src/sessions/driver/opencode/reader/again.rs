//! The reader of a process that an earlier oso started, made again from what its host's log holds: the
//! lines opencode wrote and those the oso before wrote, in their order (ADR 0341, step 7.4).
//!
//! Must not depend on: threads, files, sockets or the UI; it is given lines, and gives events and lines.
//!
//! - It reads each line as the oso before did, so that it remembers what that one did: whose requests are
//!   open, what waits for an answer, and the next request's number.
//! - It sends nothing by itself meanwhile. An answer that a line needs, and that the oso before did not
//!   write, is given at the end: opencode waits for it.
//! - A request that is not open any more is not told, nor that it closed.
//! - What joined a turn before and is not known to be read is in doubt here: no prompt goes for it.
//! - Earlier turns that the oso before loaded are left out: `loading` has a process of its own for them.
//! - **A gap**, as the host's log drops the oldest lines of a turn that fills it, is no line here. The lines
//!   that `stream::host::holding` pins are never in one, so that the prompt, its cancel, what is open and the
//!   next number stay right. What it can take is what the turn said, how many of its requests were refused,
//!   and the number of a request that was answered, which may be used again.
//! - A start that was not over comes to nothing here: its caller ends the session and resumes it.

use super::super::super::acp::connection::Sent;
use super::super::super::acp::written::{Written, written};
use super::super::super::acp::{Id, parse};
use super::loading::Loading;
use super::{Gave, Own, Reader, Told, steering};
use crate::sessions::driver::event::Event;

/// One line of a host's log: who wrote it, and its number.
#[derive(Clone, Copy, Debug)]
pub enum Logged<'a> {
    Opencode(u64, &'a [u8]),
    Oso(u64, &'a [u8]),
}

/// A reader made again.
#[derive(Debug)]
pub struct Again {
    pub reader: Reader,
    /// What the lines say, each with its line's number. The person's messages are [`Event::Wrote`].
    pub told: Vec<(u64, Told)>,
    /// The answers that opencode still waits for.
    pub reply: Vec<String>,
}

/// Why there is no reader after some lines: its start was not over, or came to nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotOver {
    /// Whether the lines show that opencode never opened a conversation: a new one was asked for or was to be, and
    /// no answer said that it is there, or that it will not be. Not so where that cannot be told. The lines of a
    /// resume that ended before it asked look the same: who knows its conversation knows better.
    pub never_opened: bool,
}

impl Reader {
    /// The reader after `lines`, which name its conversation and directory, of a session `hooked` as [`Reader::hooked`] says.
    ///
    /// # Errors
    ///
    /// Its start was not over, or came to nothing.
    pub fn made_again<'a>(
        lines: impl IntoIterator<Item = Logged<'a>>,
        hooked: bool,
    ) -> Result<Again, NotOver> {
        let mut reader = Self {
            silent: true,
            hooked,
            ..Self::default()
        };
        let mut told = Vec::new();
        let mut reply: Vec<(Id, String)> = Vec::new();
        for line in lines {
            match line {
                Logged::Opencode(seq, line) => {
                    let Gave {
                        told: said,
                        reply: lines,
                    } = reader.take(parse(line));
                    told.extend(said.into_iter().map(|told| (seq, told)));
                    reply.extend(lines.into_iter().filter_map(|line| {
                        match written(line.as_bytes()) {
                            Written::Answer { id, .. } => Some((id, line)),
                            _ => None,
                        }
                    }));
                }
                Logged::Oso(seq, line) => {
                    let written = written(line);
                    if let Written::Answer { id, .. } = &written
                        && let Some(at) = reply.iter().position(|(waits, _)| waits == id)
                    {
                        // The answer this reader would have given by itself.
                        reply.remove(at);
                        continue;
                    }
                    told.extend(
                        reader
                            .wrote(&written)
                            .map(|event| (seq, Told::Event(event))),
                    );
                }
            }
        }
        reader.silent = false;
        if !(reader.begin.is_open() && reader.connection.settled()) {
            return Err(NotOver {
                never_opened: reader.begin.waits_to_open()
                    && reader.session.is_none()
                    && !reader.prompted(),
            });
        }
        told.retain(|(_, told)| reader.still(told));
        reader.steering.doubt();
        steering::not_sent_since(&mut told);
        let reply = reply.into_iter().map(|(_, line)| line).collect();
        Ok(Again {
            reader,
            told,
            reply,
        })
    }

    /// The oso before wrote `written`: what that tells.
    fn wrote(&mut self, written: &Written) -> Option<Event> {
        self.connection.wrote(written);
        match written {
            Written::Open(opening) => {
                // It may be the second time.
                self.begin.again();
                self.directory.clone_from(&opening.directory);
                self.session.clone_from(&opening.session);
                self.loading = opening.loads.then(Loading::default);
                None
            }
            Written::Request {
                number,
                what: Sent::Other,
                text: Some(text),
            } => Some(Event::Steered {
                text: text.clone(),
                id: self.steering.sent(*number),
            }),
            Written::Request {
                what: Sent::Prompt,
                text: None,
                ..
            } => {
                // An empty one: it goes once.
                self.steering.doubt();
                None
            }
            Written::Request {
                number,
                text: Some(text),
                ..
            } => {
                self.taken.sent(*number, text);
                self.steering.doubt();
                Some(Event::Wrote(text.clone()))
            }
            _ => None,
        }
    }

    /// Whether `told`, of a line read again, is still to be told.
    fn still(&self, told: &Told) -> bool {
        let open = |name: &str| self.request(name).is_some();
        match told {
            Told::Event(Event::Cancel(_)) | Told::Own(Own::Loaded(_) | Own::Start(_)) => false,
            Told::Event(Event::Request(request)) => open(request.id()),
            Told::Own(Own::Ask(name) | Own::Form(name)) => open(name),
            Told::Event(_) | Told::Own(Own::Said(_)) => true,
            // The host's reader says it itself, once.
            #[cfg(unix)]
            Told::Own(Own::Replayed) => false,
        }
    }
}
