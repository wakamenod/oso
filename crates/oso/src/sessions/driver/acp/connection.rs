//! What oso remembers of one connection to an ACP agent (ADR 0341, section 1): the requests of
//! its own that wait for an answer, the agent's that wait for the person's, and the tool calls
//! that later lines only name.
//!
//! Must not depend on: threads, files, processes or the UI; a value one thread owns, which reads
//! a line and gives what it says and the lines to write back.
//!
//! - An answer names only its request's id, so [`Connection::send`] keeps what each asked.
//! - Each request of the agent's gets one answer: the person's, or one of oso's own where it is
//!   not served, is withdrawn, comes once the turn is cancelled, or is one too many.
//! - A request with the id of one still open closes both, refused: an answer could be taken for
//!   either's.
//! - A cancel answers every open request of its session, and those that come until the prompt is
//!   answered. The updates of that time are read as any others.
//! - A permission request may leave out the call's input, which an earlier update gave.
//!   [`Input::Earlier`] says so, and [`Connection::allow`] writes no allow for it, nor for a call
//!   whose input is not known, until the author decides (the author, 2026-12-23).
//! - What is kept is bounded: past [`MAX_SENT`] nothing more is sent, past [`MAX_OPEN`] a request
//!   is refused, and past [`MAX_CALLS`] the call changed longest ago is forgotten.

mod again;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, VecDeque};

use serde_json::{Map, Value};

use super::ask::Ask;
use super::fields::{List, Raw, Text};
use super::form::{Form, Given};
use super::handshake::{self, Agent, Opened};
use super::options::{self, ConfigOption};
use super::prompt::{self, Ended};
use super::tools::{Kind, ToolCall};
use super::update::{Notice, Update};
use super::{Failure, Id, Line, parse, refuse};

/// The most requests of oso's that wait for an answer at once.
pub const MAX_SENT: usize = 64;
/// The most requests of the agent's open at once.
pub const MAX_OPEN: usize = 32;
/// The numbers from here on are not counted up: their sender picks them ([`Connection::send_as`]). No
/// counted one comes near them: at a request a second, a process would take 31 years.
pub const PICKED: u64 = 1_000_000_000;
/// The most tool calls remembered.
pub const MAX_CALLS: usize = 256;

/// What a request of oso's asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sent {
    Initialize,
    Open,
    /// The prompt whose answer ends the turn: one at a time.
    Prompt,
    Set,
    /// One of the agent's own, whose answer its driver reads. oso sends one kind alone, opencode's steering, so a
    /// reader made again that has one waiting has a running session ([`Connection::settled`]).
    Other,
}

/// What came of a request of oso's.
pub type Outcome<T> = Result<T, Refusal>;

/// Why a request of oso's came to nothing.
#[derive(Clone, Debug, PartialEq)]
pub enum Refusal {
    Failed(Failure),
    /// Its result is not one of what was asked.
    Unread,
}

/// What a line says, told with what is remembered.
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    Initialized(Outcome<Agent>),
    Opened(Outcome<Opened>),
    TurnEnded(Outcome<Ended>),
    Set(Outcome<List<ConfigOption>>),
    /// The answer to the [`Sent::Other`] of this number.
    Answered(u64, Outcome<Value>),
    Update(Box<Notice>),
    /// A request to put to the person, which [`Connection::request`] gives.
    Asked(Id),
    /// An open request that the agent withdrew, answered as cancelled.
    Withdrawn(Id),
    /// An open request whose id came again: both were refused.
    Closed(Id),
    /// A request that was refused, and never open.
    Refused,
    /// A request answered as cancelled, and never open: its turn is being stopped.
    Cancelled,
    Other {
        method: String,
        params: Map<String, Value>,
    },
    /// An answer to nothing that oso asked, or a withdrawal of nothing open.
    Stray,
    Unreadable {
        bytes: usize,
    },
}

/// A line read.
#[derive(Clone, Debug, PartialEq)]
pub struct Read {
    pub said: Said,
    /// The lines to write back, in order.
    pub reply: Vec<String>,
}

/// An open request of the agent's.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    Ask(Box<Asked>),
    Form(Form),
}

/// A permission request, and what earlier lines said of its call.
#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
    pub ask: Ask,
    pub earlier: Option<Known>,
}

/// What the updates of a tool call said of it so far.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Known {
    pub name: Option<Text>,
    pub title: Option<Text>,
    pub kind: Option<Kind>,
    pub input: Option<Raw>,
}

/// Where the input of a call that asks comes from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Input<'a> {
    /// The request itself.
    Asked(&'a Raw),
    /// Only an earlier update: the request does not say that it still holds.
    Earlier(&'a Raw),
    /// Neither gave one.
    Unknown,
}

impl Asked {
    pub fn input(&self) -> Input<'_> {
        let earlier = self.earlier.as_ref().and_then(|call| call.input.as_ref());
        match (&self.ask.call.input, earlier) {
            (Some(input), _) => Input::Asked(input),
            (None, Some(input)) => Input::Earlier(input),
            (None, None) => Input::Unknown,
        }
    }
}

impl Request {
    fn id(&self) -> &Id {
        match self {
            Self::Ask(asked) => &asked.ask.id,
            Self::Form(form) => &form.id,
        }
    }

    /// Whether it is about `session`, as one that names none may be.
    fn of(&self, session: &str) -> bool {
        match self {
            Self::Ask(asked) => asked.ask.session == session,
            Self::Form(form) => form.session.as_deref().is_none_or(|own| own == session),
        }
    }

    /// The line that says that no one will answer it, as its turn was cancelled.
    fn cancelled(&self) -> String {
        match self {
            Self::Ask(asked) => asked.ask.cancelled(),
            Self::Form(form) => form.cancel(),
        }
    }

    /// The line that refuses it.
    fn refused(&self) -> String {
        match self {
            Self::Ask(asked) => asked.ask.reject(),
            Self::Form(form) => form.decline(),
        }
    }
}

/// What oso did to the turn that its prompt started.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Turn {
    /// It sent a cancel.
    pub cancelled: bool,
    /// The permission requests it refused, for the person or by itself.
    pub refused: usize,
    /// The number of its prompt, while that waits for its answer.
    pub prompt: Option<u64>,
}

/// One connection.
#[derive(Debug, Default)]
pub struct Connection {
    /// The number of the last request sent.
    last: u64,
    sent: HashMap<u64, Sent>,
    /// The session whose turn oso cancelled, until its prompt is answered.
    cancelling: Option<String>,
    /// The permission requests refused since the last prompt.
    refused: usize,
    open: Vec<Request>,
    /// By session and call, the one changed last at the end.
    calls: VecDeque<((String, String), Known)>,
}

impl Connection {
    /// The number and the line of a request that asks for `what`, which `line` writes under that
    /// number. `None`, with nothing to write, while a prompt waits for its answer and this is
    /// another, or while [`MAX_SENT`] wait.
    pub fn send(&mut self, what: Sent, line: impl FnOnce(u64) -> String) -> Option<(u64, String)> {
        let number = self.last + 1;
        let line = self.send_as(number, what, line)?;
        self.last = number;
        Some((number, line))
    }

    /// As [`Connection::send`], under `number`, one from [`PICKED`] on that was not sent before: one that an oso
    /// made again without its line does not give to another request, whose answer it would else seem.
    pub fn send_as(
        &mut self,
        number: u64,
        what: Sent,
        line: impl FnOnce(u64) -> String,
    ) -> Option<String> {
        let second = what == Sent::Prompt && self.prompted();
        if second || self.sent.len() >= MAX_SENT {
            return None;
        }
        if what == Sent::Prompt {
            self.refused = 0;
        }
        self.sent.insert(number, what);
        Some(line(number))
    }

    /// Whether a prompt waits for its answer.
    pub fn prompted(&self) -> bool {
        self.sent.values().any(|sent| *sent == Sent::Prompt)
    }

    /// Whether a set of an option waits for its answer.
    pub fn setting(&self) -> bool {
        self.sent.values().any(|sent| *sent == Sent::Set)
    }

    /// The turn as it is now. The answer to the prompt ends it, so what it was then is to be
    /// asked before that line is read.
    pub fn turn(&self) -> Turn {
        Turn {
            cancelled: self.cancelling.is_some(),
            refused: self.refused,
            prompt: (self.sent.iter())
                .find_map(|(number, sent)| matches!(sent, Sent::Prompt).then_some(*number)),
        }
    }

    /// A turn that no prompt started is over: how many permission requests of it were refused.
    pub fn over(&mut self) -> usize {
        std::mem::take(&mut self.refused)
    }

    /// The open request `id`.
    pub fn request(&self, id: &Id) -> Option<&Request> {
        self.open.iter().find(|request| request.id() == id)
    }

    /// The lines that cancel the turn of `session`, and with it each open request of it.
    pub fn cancel(&mut self, session: &str) -> Vec<String> {
        if self.prompted() {
            self.cancelling = Some(session.to_owned());
        }
        let mut lines = vec![prompt::cancel(session)];
        self.open.retain(|request| {
            let of = request.of(session);
            if of {
                lines.push(request.cancelled());
            }
            !of
        });
        lines
    }

    /// The line that lets the call of the open request `id` run once. `None`, the request still
    /// open, when it offers no such answer or did not itself give the call's input.
    pub fn allow(&mut self, id: &Id) -> Option<String> {
        let Some(Request::Ask(asked)) = self.request(id) else {
            return None;
        };
        let Input::Asked(_) = asked.input() else {
            return None;
        };
        let line = asked.ask.allow()?;
        self.close(id);
        Some(line)
    }

    /// The line that refuses the open request `id`.
    pub fn reject(&mut self, id: &Id) -> Option<String> {
        self.close(id).map(|request| self.refuse(&request))
    }

    /// The line that sends what the person gave the open form `id`.
    pub fn accept(&mut self, id: &Id, given: &[(String, Given)]) -> Option<String> {
        let Some(Request::Form(form)) = self.request(id) else {
            return None;
        };
        let line = form.accept(given);
        self.close(id);
        Some(line)
    }

    /// The line that refuses `request`, which counts.
    fn refuse(&mut self, request: &Request) -> String {
        self.refused += usize::from(matches!(request, Request::Ask(_)));
        request.refused()
    }

    fn close(&mut self, id: &Id) -> Option<Request> {
        let at = self.open.iter().position(|request| request.id() == id)?;
        Some(self.open.remove(at))
    }

    /// Reads `line`, one line of the agent's without its `\n`.
    pub fn read(&mut self, line: &[u8]) -> Read {
        self.take(parse(line))
    }

    /// Takes `line`, one line of the agent's as [`parse`] read it.
    pub fn take(&mut self, line: Line) -> Read {
        let said = match line {
            Line::Ask(ask) => {
                let earlier = self.known(&ask.session, &ask.call.id).cloned();
                return self.asked(Request::Ask(Box::new(Asked { ask: *ask, earlier })));
            }
            Line::Form(form) => return self.asked(Request::Form(*form)),
            Line::Unserved { id, method, why } => {
                return self.turned_down(&id, refuse(&id, &method, why));
            }
            Line::Withdrawn(id) => {
                if let Some(request) = self.close(&id) {
                    return Read {
                        said: Said::Withdrawn(id),
                        reply: vec![request.cancelled()],
                    };
                }
                Said::Stray
            }
            Line::Update(notice) => {
                if let Update::Tool(call) | Update::ToolChanged(call) = &notice.update {
                    self.learn(&notice.session, call);
                }
                Said::Update(notice)
            }
            Line::Answer { id, outcome } => self.answered(id.as_ref(), outcome),
            Line::Other { method, params } => Said::Other { method, params },
            Line::Unreadable { bytes } => Said::Unreadable { bytes },
        };
        Read {
            said,
            reply: Vec::new(),
        }
    }

    /// A request that oso serves: open from now on, or answered at once.
    fn asked(&mut self, request: Request) -> Read {
        let id = request.id().clone();
        if self.request(&id).is_some() || self.open.len() >= MAX_OPEN {
            let line = self.refuse(&request);
            return self.turned_down(&id, line);
        }
        let cancelling = self.cancelling.as_deref();
        if cancelling.is_some_and(|session| request.of(session)) {
            return Read {
                said: Said::Cancelled,
                reply: vec![request.cancelled()],
            };
        }
        self.open.push(request);
        Read {
            said: Said::Asked(id),
            reply: Vec::new(),
        }
    }

    /// A request answered with `line` at once, and with it an open one of the same id.
    fn turned_down(&mut self, id: &Id, line: String) -> Read {
        match self.close(id) {
            Some(open) => Read {
                said: Said::Closed(id.clone()),
                reply: vec![self.refuse(&open), line],
            },
            None => Read {
                said: Said::Refused,
                reply: vec![line],
            },
        }
    }

    fn answered(&mut self, id: Option<&Id>, outcome: Result<Value, Failure>) -> Said {
        let sent = match id {
            Some(Id::Number(number)) => u64::try_from(*number)
                .ok()
                .and_then(|number| self.sent.remove_entry(&number)),
            _ => None,
        };
        let Some((number, sent)) = sent else {
            return Said::Stray;
        };
        let outcome = outcome.map_err(Refusal::Failed);
        match sent {
            Sent::Initialize => Said::Initialized(told(outcome, handshake::agent)),
            Sent::Open => Said::Opened(told(outcome, handshake::opened)),
            Sent::Prompt => {
                self.cancelling = None;
                Said::TurnEnded(outcome.map(|result| prompt::ended(&result)))
            }
            Sent::Set => Said::Set(told(outcome, options::changed)),
            Sent::Other => Said::Answered(number, outcome),
        }
    }

    fn known(&self, session: &str, call: &str) -> Option<&Known> {
        let mut calls = self.calls.iter();
        let ((_, _), known) = calls.find(|((of, id), _)| of == session && id == call)?;
        Some(known)
    }

    /// Keeps what `call` says of itself, over what was known of it.
    fn learn(&mut self, session: &str, call: &ToolCall) {
        let key = (session.to_owned(), call.id.clone());
        let at = self.calls.iter().position(|(of, _)| *of == key);
        let known = at.and_then(|at| self.calls.remove(at));
        let mut known = known.map(|(_, known)| known).unwrap_or_default();
        update(&mut known.name, call.name.as_ref());
        update(&mut known.title, call.title.as_ref());
        update(&mut known.kind, call.kind.as_ref());
        update(&mut known.input, call.input.as_ref());
        if self.calls.len() >= MAX_CALLS {
            self.calls.pop_front();
        }
        self.calls.push_back((key, known));
    }
}

fn update<T: Clone>(known: &mut Option<T>, new: Option<&T>) {
    if let Some(new) = new {
        *known = Some(new.clone());
    }
}

/// What `read` makes of a result.
fn told<T>(outcome: Outcome<Value>, read: impl FnOnce(&Value) -> Option<T>) -> Outcome<T> {
    outcome.and_then(|result| read(&result).ok_or(Refusal::Unread))
}
