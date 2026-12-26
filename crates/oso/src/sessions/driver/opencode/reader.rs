//! The common events of an opencode session, from its lines (ADR 0341, section 2): a value the
//! reading thread owns, as an answer carries only its request's id and an update only what
//! changed.
//!
//! Must not depend on: threads, files, processes or the UI; what it is given is a line, and what
//! it gives is events and lines to write back.
//!
//! - [`Reader::read`] gives what a line says in order: common events, and as an [`Own`] what no
//!   common event says, or not wholly.
//! - ACP numbers no blocks and says no block's end. `lanes` numbers a message's text and
//!   thinking, and ends a block when something else comes: another kind or message, a call, a
//!   compaction or the turn's end. Then it is given whole.
//! - A call is given as `calls` says: that it starts, then what it works on, then its result,
//!   each once.
//! - A subagent's updates have a lane of their own, so that its text never mixes with the
//!   session's. They all have a parent, and an update that does not say readably whose it is, is
//!   given as no event.
//! - A request may be allowed only when `asks` can show all of what would run. One that names its
//!   call but does not say that is an event the person may only deny; any other is an [`Own::Ask`],
//!   which stays open. [`Reader::allow`] never allows either. So the connection is the reader's own:
//!   nothing outside can answer past it.
//! - A turn was interrupted only where oso sent a cancel. opencode says `cancelled` of one it
//!   ended for a refused permission too, which is done, with its denials counted.
//! - It starts the session itself, as [`Begin`] says: `session/new` once the version is known, or
//!   `session/resume` for a conversation there is already, which sends nothing of its turns again, or
//!   `session/load`, which sends them all (`loading`); and the person's first message once the session is
//!   open and the plugin's word stands.
//! - No line says that a turn starts, or that one opencode started itself ends. Its caller hears of
//!   both from oso's plugin (`turns`), and tells the end by [`Reader::over`].

pub mod again;
mod asks;
mod calls;
pub(super) mod lanes;
pub mod loading;
mod results;
mod starting;
mod taken;
#[cfg(test)]
mod tests;

use std::collections::HashSet;

use serde_json::Value;

use super::begin::{Begin, Why};
use super::lines::{self, ChildEvent, ChildStatus, Whose};
use super::plugin::lines as plugin;
use crate::sessions::driver::acp::connection::{
    Asked, Connection, Outcome, Refusal, Request, Said, Sent, Turn,
};
use crate::sessions::driver::acp::fields::List;
use crate::sessions::driver::acp::form::Given;
use crate::sessions::driver::acp::options::{About, ConfigOption, Setting};
#[cfg(test)]
use crate::sessions::driver::acp::parse;
use crate::sessions::driver::acp::prompt::{Ended, Stop};
use crate::sessions::driver::acp::tools::{self, ToolCall};
use crate::sessions::driver::acp::update::{Compaction, Stage, Update};
use crate::sessions::driver::acp::{Id, Line};
use crate::sessions::driver::event::session::Ready;
use crate::sessions::driver::event::turn::{Compacted, Fault, How, Status, TurnEnded};
use crate::sessions::driver::event::{Event, ask};
use calls::Calls;
use lanes::{Kind, Lanes};
use loading::{Loaded, Loading};
use taken::Taken;

/// JSON-RPC's code, as ACP has it, for a request that was cancelled.
const CANCELLED: i64 = -32800;
/// The most subagents counted as running.
pub const MAX_CHILDREN: usize = 64;

/// What a line gave.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gave {
    /// What it says, in order.
    pub told: Vec<Told>,
    /// The lines to write back, in order.
    pub reply: Vec<String>,
}

/// Something that a line says.
#[derive(Clone, Debug, PartialEq)]
pub enum Told {
    Event(Event),
    Own(Own),
}

/// What no common event says, for step 6 of ADR 0341 to pick from. A request has the name that
/// an [`Event::Cancel`] of it has.
#[derive(Clone, Debug, PartialEq)]
pub enum Own {
    /// A permission request that does not itself say readably what would run, or whose call it
    /// is. It is open, may be shown and refused, and is never allowed.
    Ask(String),
    /// A form to fill, open: the agent's questions, until step 8 maps them.
    Form(String),
    /// Where the session's start is, once it changes.
    Start(Start),
    /// The conversation's earlier turns, before anything of the session itself.
    Loaded(Box<Loaded>),
    /// A host's log was handed on whole: what comes after is new. The reader itself never says it.
    #[cfg(unix)]
    Replayed,
    /// Anything else, as it was read. What the events before it say of the same line is in it
    /// too.
    Said(Box<Said>),
}

/// Where a session's start is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Start {
    /// `session/new` is to be sent again in a moment, by [`Reader::again`].
    Waits,
    /// It takes messages, and the first one went, if there was one.
    Ready,
    Failed(Why),
}

/// Whose an update is.
#[derive(Clone, Copy, Debug)]
struct Of<'a> {
    session: &'a str,
    /// What the events of a subagent have as their parent; none for the session's own.
    parent: Option<&'a str>,
}

/// The reader of one process's lines.
#[derive(Debug, Default)]
pub struct Reader {
    connection: Connection,
    directory: String,
    /// How it starts, and whether it may be sent a message.
    begin: Begin,
    /// The conversation, once it is known.
    session: Option<String>,
    version: String,
    /// The model the options say; empty until they do.
    model: String,
    /// The size of the model's context window, and what the session cost so far in dollars.
    window: Option<u64>,
    cost: Option<f64>,
    lanes: Lanes,
    calls: Calls,
    taken: Taken,
    /// The subagents that run.
    children: HashSet<String>,
    /// The compaction told of last, once it has ended.
    compacted: Option<String>,
    /// How the open prompt's turn ended, where that is known before its answer.
    told: Option<How>,
    /// Its earlier turns, from its start until the load of them is answered; none where none are asked for.
    loading: Option<Loading>,
    /// It sends nothing by itself, as `again` reads what was written before.
    silent: bool,
}

impl Reader {
    /// A reader of the session that works in `directory`: `earlier` is its conversation's id, for
    /// one loaded or resumed.
    pub fn new(directory: String, earlier: Option<String>) -> Self {
        Self {
            directory,
            session: earlier,
            ..Self::default()
        }
    }

    /// The number and the line of a request that asks for `what`, as [`Connection::send`] says.
    pub fn send(&mut self, what: Sent, line: impl FnOnce(u64) -> String) -> Option<(u64, String)> {
        self.connection.send(what, line)
    }

    /// Whether a prompt waits for its answer.
    pub fn prompted(&self) -> bool {
        self.connection.prompted()
    }

    /// The lines that cancel the session's turn, and each open request with it.
    pub fn cancel(&mut self) -> Vec<String> {
        let session = self.session.as_deref();
        session.map_or_else(Vec::new, |session| self.connection.cancel(session))
    }

    /// The turn that opencode started itself is over, and `how`: what that gives, `cut` if oso
    /// interrupted it.
    pub fn over(&mut self, how: plugin::How, cut: bool) -> Vec<Event> {
        let refused = self.connection.over();
        self.ends(ended_so(how, cut), refused, None)
    }

    /// The lines that cancel the turn of a prompt that opencode does not answer, though its turn is
    /// over: it ended as `how` says, whatever the answer to the cancel is.
    pub fn free(&mut self, how: plugin::How) -> Vec<String> {
        if !self.prompted() {
            return Vec::new();
        }
        self.told = Some(ended_so(how, self.connection.turn().cancelled));
        self.cancel()
    }

    /// The open request of this name.
    pub fn request(&self, name: &str) -> Option<&Request> {
        self.connection.request(&Id::named(name)?)
    }

    /// The line that lets the call of the open request `name` run once. `None`, the request
    /// still open, for one that was no [`Event::Request`], or that offers no such answer.
    pub fn allow(&mut self, name: &str) -> Option<String> {
        let Some(Request::Ask(asked)) = self.request(name) else {
            return None;
        };
        self.asks_wholly(asked)?;
        self.connection.allow(&Id::named(name)?)
    }

    /// The line that refuses the open request `name`.
    pub fn reject(&mut self, name: &str) -> Option<String> {
        self.connection.reject(&Id::named(name)?)
    }

    /// The line that sends what the person gave the open form `name`.
    pub fn accept(&mut self, name: &str, given: &[(String, Given)]) -> Option<String> {
        self.connection.accept(&Id::named(name)?, given)
    }

    /// The conversation, once it is known.
    #[cfg(all(test, unix))]
    pub fn session(&self) -> Option<&str> {
        self.session.as_deref()
    }

    /// Reads `line`, one line of the agent's without its `\n`.
    #[cfg(test)]
    pub fn read(&mut self, line: &[u8]) -> Gave {
        self.take(parse(line))
    }

    /// Takes `line`, one line of the agent's as [`parse`] read it.
    pub fn take(&mut self, line: Line) -> Gave {
        let turn = self.connection.turn();
        let mut read = self.connection.take(line);
        let (line, start) = self.starts(&read.said);
        read.reply.extend(line);
        if self.loading.is_some() {
            return self.loads(read, start, turn);
        }
        let (events, own) = self.told(read.said, turn);
        let events = events.into_iter().map(Told::Event);
        let own = own.into_iter().chain(start.map(Own::Start));
        Gave {
            told: events.chain(own.map(Told::Own)).collect(),
            reply: read.reply,
        }
    }

    /// What `said` gives, when the turn was as `turn` says before it.
    fn told(&mut self, said: Said, turn: Turn) -> (Vec<Event>, Option<Own>) {
        let events = match &said {
            Said::Initialized(outcome) => {
                if let Ok(agent) = outcome {
                    self.version.clone_from(&agent.version.text);
                }
                Vec::new()
            }
            Said::Opened(outcome) => match outcome {
                Ok(opened) => {
                    self.options(opened.options.as_ref());
                    self.opened(opened.session.as_deref())
                }
                Err(_) => Vec::new(),
            },
            Said::Set(outcome) => {
                self.options(outcome.as_ref().ok());
                Vec::new()
            }
            Said::TurnEnded(outcome) => self.turn_ended(outcome, turn),
            Said::Update(notice) if self.session.as_deref() == Some(&notice.session) => {
                let mut events = self.reacts(&notice.update);
                let update = self.update(&notice.update);
                let whole = update.is_some();
                events.extend(update.into_iter().flatten());
                if whole && (notice.meta.is_none() || of_a_call(&notice.update)) {
                    return (events, None);
                }
                events
            }
            Said::Asked(id) => return self.asked(id),
            // Whichever it was, an event's or an `Own`'s.
            Said::Closed(id) => return (vec![Event::Cancel(Some(id.name()))], None),
            Said::Other { method, params } if method == lines::CHILD_UPDATE => {
                match lines::child_update(params) {
                    Some(child) if self.session.as_ref() == Some(&child.root) => {
                        let (events, whole) = self.child(&child.child.id, &child.event);
                        if whole {
                            return (events, None);
                        }
                        events
                    }
                    _ => Vec::new(),
                }
            }
            Said::Unreadable { bytes } => return (vec![Event::Unreadable { bytes: *bytes }], None),
            Said::Update(_)
            | Said::Other { .. }
            | Said::Answered(..)
            | Said::Refused
            | Said::Stray => Vec::new(),
        };
        (events, Some(Own::Said(Box::new(said))))
    }

    /// What the request `id`, open from now on, gives.
    fn asked(&mut self, id: &Id) -> (Vec<Event>, Option<Own>) {
        let asked = match self.connection.request(id) {
            Some(Request::Ask(asked)) => asked.clone(),
            Some(Request::Form(_)) => return (Vec::new(), Some(Own::Form(id.name()))),
            None => return (Vec::new(), None),
        };
        let readable = self.is_ours(&asked).then_some(&asked.ask);
        let Some(mut request) =
            readable.and_then(|ask| asks::asked(ask).or_else(|| asks::ungiven(ask)))
        else {
            return (Vec::new(), Some(Own::Ask(id.name())));
        };
        // What it asks is the call's as it is now, which its row must show first. Asking, it has
        // its input whole, as one that runs does.
        let call = ToolCall {
            status: Some(tools::Status::Running),
            ..asked.ask.call
        };
        let mut events = self.reacts_with(&call);
        events.extend(self.call(&call).into_iter().flatten());
        // One that ran before it asked has a row already, which shows what it was given then.
        let session = match lines::whose(call.meta.as_ref()) {
            Whose::Child(child) => {
                request.task = child.title.map(|title| title.text);
                Some(child.id)
            }
            _ => self.session.clone(),
        };
        let same = session.is_some_and(|session| self.calls.as_given(&session, &call.id));
        if request.call.input.is_some() {
            request.row = ask::Row::Compared { same };
        }
        events.push(Event::Request(Box::new(ask::Request::Asked(request))));
        (events, None)
    }

    /// `asked` as the person can be asked to allow it; `None` for one that does not say all of what
    /// would run, or that is not readably the session's or a subagent's of it.
    fn asks_wholly(&self, asked: &Asked) -> Option<ask::Asked> {
        (self.is_ours(asked)).then(|| asks::asked(&asked.ask))?
    }

    /// Whether `asked` is readably the session's or a subagent's of it.
    fn is_ours(&self, asked: &Asked) -> bool {
        lines::whose(asked.ask.call.meta.as_ref()) != Whose::Unknown
            && self.session.as_ref() == Some(&asked.ask.session)
    }

    /// The session is open: `new` is its id, where the answer gives one. With an id that it cannot be, by
    /// [`Self::conversation`], it is not ready, and keeps the one it has.
    fn opened(&mut self, new: Option<&str>) -> Vec<Event> {
        let Some(conversation) = self.conversation(new) else {
            return Vec::new();
        };
        self.session = Some(conversation.clone());
        vec![Event::Ready {
            ready: Ready {
                conversation,
                directory: self.directory.clone(),
                model: self.model.clone(),
                version: self.version.clone(),
            },
            init: Default::default(),
        }]
    }

    /// Notes the model that `options` say is in use.
    fn options(&mut self, options: Option<&List<ConfigOption>>) {
        let options = options.into_iter().flat_map(|options| &options.read);
        for option in options {
            if let (About::Model, Setting::Choice { now, .. }) = (&option.about, &option.setting) {
                let now = now.clone().unwrap_or_default();
                if now != self.model {
                    // The window was the model's before.
                    self.window = None;
                    self.model = now;
                }
            }
        }
    }

    /// What `update`, of the session itself, gives; `None` for one that no common event says.
    fn update(&mut self, update: &Update) -> Option<Vec<Event>> {
        let session = self.session.clone()?;
        let own = Of {
            session: &session,
            parent: None,
        };
        match update {
            Update::Tool(call) | Update::ToolChanged(call) => self.call(call),
            Update::Compaction(compaction) => {
                let mut events = self.lanes.end(&session);
                events.extend(self.compaction(compaction));
                Some(events)
            }
            Update::Options(options) => {
                self.options(Some(options));
                None
            }
            Update::Usage { size, cost, .. } => {
                self.window = Some(*size);
                let dollars = cost.as_ref().filter(|cost| cost.currency == "USD");
                self.cost = dollars.map(|cost| cost.amount).or(self.cost);
                None
            }
            update => self.said(own, update),
        }
    }

    /// What `update` gives of a message that is `of`'s, whichever session's that is.
    fn said(&mut self, of: Of<'_>, update: &Update) -> Option<Vec<Event>> {
        let (kind, chunk) = match update {
            Update::Reply(chunk) => (Kind::Reply, chunk),
            Update::Thought(chunk) => (Kind::Thought, chunk),
            Update::Person(chunk) => (Kind::Person, chunk),
            _ => return None,
        };
        Some(self.lanes.chunk(of, kind, chunk, &self.model))
    }

    /// What a call of the session's lines gives, which may be a subagent's; `None` when it does
    /// not say readably whose it is.
    fn call(&mut self, call: &ToolCall) -> Option<Vec<Event>> {
        match lines::whose(call.meta.as_ref()) {
            Whose::Own => {
                let session = self.session.clone()?;
                Some(self.change(
                    Of {
                        session: &session,
                        parent: None,
                    },
                    call,
                ))
            }
            Whose::Child(child) => Some(self.change(subagent(&child.id), call)),
            Whose::Unknown => None,
        }
    }

    fn change(&mut self, of: Of<'_>, call: &ToolCall) -> Vec<Event> {
        let mut events = Vec::new();
        if !self.calls.knows(of.session, &call.id) {
            events = self.lanes.end(of.session);
        }
        events.extend(self.calls.change(of, call, &self.model));
        events
    }

    /// What a subagent's update gives, and whether that is all it says.
    fn child(&mut self, session: &str, event: &ChildEvent) -> (Vec<Event>, bool) {
        let of = subagent(session);
        match event {
            ChildEvent::Update(Update::Tool(call) | Update::ToolChanged(call)) => {
                (self.change(of, call), true)
            }
            ChildEvent::Update(update) => match self.said(of, update) {
                Some(events) => (events, true),
                None => (Vec::new(), false),
            },
            ChildEvent::Status { status, .. } => {
                let ended = matches!(
                    status,
                    ChildStatus::Completed | ChildStatus::Failed | ChildStatus::Interrupted
                );
                let mut events = Vec::new();
                if ended {
                    events = self.lanes.end(session);
                }
                let changed = match status {
                    ChildStatus::Running if self.children.len() < MAX_CHILDREN => {
                        self.children.insert(session.to_owned())
                    }
                    _ => ended && self.children.remove(session),
                };
                if changed {
                    let tasks = self.children.len();
                    events.push(Event::Background { tasks });
                }
                (events, false)
            }
            ChildEvent::Other(_) => (Vec::new(), false),
        }
    }

    /// What a compaction gives: that it runs, and once how it ended.
    fn compaction(&mut self, compaction: &Compaction) -> Vec<Event> {
        if self.compacted.as_ref() == Some(&compaction.id) {
            return Vec::new();
        }
        let status = |status| Event::Status { status, mode: None };
        let events = match compaction.stage {
            Stage::Running => return vec![status(Status::Compacting)],
            Stage::Completed => vec![
                status(Status::Compacted { ok: true }),
                Event::Compacted(Compacted::default()),
            ],
            Stage::Failed => vec![status(Status::Compacted { ok: false })],
            // It ended, and nothing went wrong.
            Stage::Cancelled => vec![status(Status::Compacted { ok: true })],
            Stage::Other(_) => return Vec::new(),
        };
        self.compacted = Some(compaction.id.clone());
        events
    }

    /// The end of the turn that oso's prompt started, and that oso did `turn` to.
    fn turn_ended(&mut self, outcome: &Outcome<Ended>, turn: Turn) -> Vec<Event> {
        let failed = |kind| How::Failed { kind, why: None };
        let how = match outcome {
            Ok(ended) => match &ended.why {
                Stop::Done => How::Done,
                Stop::Cancelled if turn.cancelled => How::Interrupted,
                // For a permission refused.
                Stop::Cancelled => How::Done,
                Stop::MaxTokens => failed(Fault::TokenLimit),
                Stop::MaxRequests => failed(Fault::TurnLimit),
                Stop::Refused => failed(Fault::Refused),
                Stop::Other(why) => failed(Fault::Other(why.clone())),
            },
            Err(Refusal::Failed(failure)) if turn.cancelled && failure.code == Some(CANCELLED) => {
                How::Interrupted
            }
            Err(Refusal::Failed(failure)) => How::Failed {
                kind: (failure.code).map_or(Fault::Error, |code| Fault::Other(code.to_string())),
                why: Some(failure.message.text.clone()).filter(|why| !why.is_empty()),
            },
            Err(Refusal::Unread) => failed(Fault::Error),
        };
        let told = self.told.take();
        // One that the plugin says is over had its turn, whatever its answer is.
        let mut events = self.answered(outcome.is_err() && told.is_none());
        // A host's log has the answer, so that the next oso knows this end again.
        let name = turn.prompt.map(|number| format!("prompt-{number}"));
        events.extend(self.ends(told.unwrap_or(how), turn.refused, name));
        events
    }

    /// What a turn's end gives, that ended as `how` says and had `denials` of its calls denied, by the
    /// `name` it has in its process.
    fn ends(&mut self, how: How, denials: usize, name: Option<String>) -> Vec<Event> {
        let conversation = self.session.clone().unwrap_or_default();
        let mut events = self.lanes.end(&conversation);
        let model = Some(&self.model).filter(|model| !model.is_empty());
        events.push(Event::TurnEnded {
            turn: TurnEnded {
                how,
                cost_usd: self.cost,
                denials,
                conversation,
                uuid: name,
                windows: model.cloned().zip(self.window).into_iter().collect(),
                ..TurnEnded::default()
            },
            local: None,
        });
        events
    }
}

/// How a turn ended that the plugin says ended as `how`: interrupted only if oso `cut` it.
fn ended_so(how: plugin::How, cut: bool) -> How {
    match how {
        plugin::How::Failed => How::Failed {
            kind: Fault::Error,
            why: None,
        },
        plugin::How::Interrupted | plugin::How::Unsaid if cut => How::Interrupted,
        // For a permission refused, as an answer's `cancelled` is.
        plugin::How::Interrupted | plugin::How::Unsaid | plugin::How::Succeeded => How::Done,
    }
}

/// Whether `update` is a call's, whose `_meta` says only whose it is.
fn of_a_call(update: &Update) -> bool {
    matches!(update, Update::Tool(_) | Update::ToolChanged(_))
}

/// Whose the updates of the subagent `session` are. ACP does not say which call started it, so
/// their parent is its session, which names no call.
fn subagent(session: &str) -> Of<'_> {
    Of {
        session,
        parent: Some(session),
    }
}

/// The value of `raw`'s field `key`, if it is text.
fn field<'a>(input: Option<&'a Value>, key: &str) -> Option<&'a str> {
    input?.get(key)?.as_str()
}
