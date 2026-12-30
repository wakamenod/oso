//! A session's tool calls, and its subagents', from updates that say only what changed: that a
//! call starts, what it works on, and what it gave, each given once (ADR 0341).
//!
//! Must not depend on: threads or the UI; a value the reader owns.
//!
//! - A call that waits may have only part of its input, such as its directory. What it works on is
//!   given once it runs, ends or asks, and does not change after that.
//! - A call is a message of its own, whose id is the call's, as ACP says of no call which message
//!   it is of.
//! - Its input is the agent's text, untrusted. A field of it is read only where opencode's own
//!   tool is known to have it; any other input is shown as JSON, cut.
//! - Past [`MAX_CALLS`] the call that ended first is forgotten, else the one that started first.

use super::forms::TOOL;
use super::results::result;
use super::{Of, field};
use crate::sessions::driver::acp::fields::Raw;
use crate::sessions::driver::acp::tools::{Kind as Hint, Status, ToolCall};
use crate::sessions::driver::event::ask::json;
use crate::sessions::driver::event::call::{
    Called, Kind, MAX_DETAIL, MAX_FIELD, MAX_PATH, Server, ToolInput,
};
use crate::sessions::driver::event::command::Command;
use crate::sessions::driver::event::incoming::Incoming;
use crate::sessions::driver::event::{
    Block, BlockKind, Event, MAX_NAME, Message, Part, Partial, Usage,
};
use crate::sessions::driver::hidden;

/// The most calls remembered.
pub const MAX_CALLS: usize = 256;
/// What the names of the tools of oso's channel start with, as opencode makes them of the
/// server's name and the tool's.
const CHANNEL: &str = "oso_";
/// The name of the tool that runs a command.
const SHELL: &str = "shell";

/// How much of a call was given.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Told {
    Start,
    Input,
    Result,
}

/// A call, as its updates said it so far.
#[derive(Debug)]
struct Call {
    session: String,
    id: String,
    name: String,
    hint: Option<Hint>,
    title: Option<String>,
    /// Its places' first, and whether it has more.
    place: Option<(String, bool)>,
    input: Option<Raw>,
    told: Told,
    /// Its input changed after what it works on was given, so its row shows an earlier one.
    changed: bool,
}

/// The calls remembered, the one that started first at the front.
#[derive(Debug, Default)]
pub(super) struct Calls(Vec<Call>);

impl Calls {
    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether call `id` of `session` was given before.
    pub(super) fn knows(&self, session: &str, id: &str) -> bool {
        self.at(session, id).is_some()
    }

    /// Whether call `id` of `session` is one of the tool that asks the person, and has no result yet.
    pub(super) fn asks(&self, session: &str, id: &str) -> bool {
        self.at(session, id)
            .is_some_and(|at| self.0[at].name == TOOL && self.0[at].told != Told::Result)
    }

    /// Whether call `id` of `session` was given with the input it has now, whole.
    pub(super) fn as_given(&self, session: &str, id: &str) -> bool {
        self.at(session, id).is_some_and(|at| !self.0[at].changed)
    }

    fn at(&self, session: &str, id: &str) -> Option<usize> {
        (self.0.iter()).position(|call| call.session == session && call.id == id)
    }

    /// What `change` gives of its call, which `model` made.
    pub(super) fn change(&mut self, of: Of<'_>, change: &ToolCall, model: &str) -> Vec<Event> {
        let mut events = Vec::new();
        let at = match self.at(of.session, &change.id) {
            Some(at) => at,
            None => {
                if self.0.len() >= MAX_CALLS {
                    let ended = self.0.iter().position(|call| call.told == Told::Result);
                    self.0.remove(ended.unwrap_or(0));
                }
                let mut call = Call::new(of.session, &change.id);
                call.learn(change);
                events.push(call.started(of));
                self.0.push(call);
                self.0.len() - 1
            }
        };
        let call = &mut self.0[at];
        if call.told == Told::Result {
            return events;
        }
        call.learn(change);
        let ended = matches!(change.status, Some(Status::Completed | Status::Failed));
        let runs = change.status == Some(Status::Running);
        if call.told == Told::Start && (ended || runs) {
            call.told = Told::Input;
            events.push(call.works_on(of, model));
        }
        if ended {
            call.told = Told::Result;
            let gave = result(change, call.command());
            // What it was is not needed to know a late update of it.
            call.input = None;
            events.push(Event::User {
                message: Incoming {
                    parent: of.parent.map(str::to_owned),
                    results: vec![gave],
                    ..Incoming::default()
                },
                origin: Default::default(),
            });
        }
        events
    }
}

impl Call {
    fn new(session: &str, id: &str) -> Self {
        Self {
            session: session.to_owned(),
            id: id.to_owned(),
            name: String::new(),
            hint: None,
            title: None,
            place: None,
            input: None,
            told: Told::Start,
            changed: false,
        }
    }

    /// Keeps what `change` says over what was known.
    fn learn(&mut self, change: &ToolCall) {
        if let Some(name) = &change.name {
            self.name.clone_from(&name.text);
        }
        if let Some(title) = &change.title {
            self.title = Some(title.text.clone());
        }
        if let Some(places) = &change.places {
            let more = places.read.len() + places.unread > 1;
            self.place = (places.read.first()).map(|place| (place.path.text.clone(), more));
        }
        self.hint = change.kind.clone().or(self.hint.take());
        if let Some(input) = &change.input {
            self.changed |= self.told != Told::Start && self.input.as_ref() != Some(input);
            self.input = Some(input.clone());
        }
    }

    /// The command it runs, whole: never its title, which is the agent's words.
    fn command(&self) -> Option<&str> {
        let input = self.input.as_ref().and_then(Raw::value);
        (self.name == SHELL).then(|| field(input, "command"))?
    }

    fn called(&self) -> Called {
        let tool = self.name.strip_prefix(CHANNEL);
        Called {
            id: self.id.clone(),
            name: self.name.clone(),
            server: tool.map(|tool| Server {
                name: CHANNEL.trim_end_matches('_').to_owned(),
                tool: tool.to_owned(),
            }),
            kind: kind(&self.name, self.hint.as_ref()),
        }
    }

    fn started(&self, of: Of<'_>) -> Event {
        Event::Partial(Partial {
            message_id: self.id.clone(),
            parent: of.parent.map(str::to_owned),
            part: Part::Start {
                index: 0,
                block: BlockKind::ToolUse(self.called()),
            },
        })
    }

    fn works_on(&self, of: Of<'_>, model: &str) -> Event {
        let call = self.called();
        let input = Box::new(self.input(call.kind));
        Event::Message(Message {
            id: self.id.clone(),
            uuid: None,
            parent: of.parent.map(str::to_owned),
            blocks: vec![Block::ToolUse { call, input }],
            usage: Some(Usage {
                model: model.to_owned(),
                context_tokens: None,
            }),
        })
    }

    fn input(&self, kind: Kind) -> ToolInput {
        let value = self.input.as_ref().and_then(Raw::value);
        let text = |key: &str, max: usize| {
            field(value, key).map(|text| text[..text.floor_char_boundary(max)].to_owned())
        };
        let (path, more) = match &self.place {
            Some((path, more)) => (Some(path.clone()), *more),
            None => (None, false),
        };
        let mut input = ToolInput {
            // One place shown for several must not pass for all of them.
            cut: more || self.input == Some(Raw::TooLong),
            ..ToolInput::default()
        };
        match kind {
            Kind::Run => {
                input.text = text("command", MAX_FIELD);
                let directory = field(value, "cwd").filter(|path| path.len() <= MAX_PATH);
                input.command = (self.command())
                    .map(|command| Box::new(Command::new(command, directory.map(str::to_owned))));
            }
            Kind::Agent => {
                input.agent = text("agent", MAX_NAME);
                input.text = text("description", MAX_FIELD);
            }
            Kind::Question => {
                input.question = value
                    .and_then(|value| value.get("questions")?.get(0)?.get("question")?.as_str())
                    .map(|text| text[..text.floor_char_boundary(MAX_FIELD)].to_owned());
            }
            _ => {
                input.path = path;
                let shown = value.map(|value| hidden::shown(&self.name, value));
                input.detail = shown.map(|value| json(&value, MAX_DETAIL, false).0);
            }
        }
        input.text = input.text.or_else(|| self.title.clone());
        input
    }
}

/// What a tool does: by its name where it is one of opencode's known here, else as ACP's kind,
/// a hint of the agent's, says. Nothing is allowed by it.
pub(super) fn kind(name: &str, hint: Option<&Hint>) -> Kind {
    match name {
        SHELL => Kind::Run,
        "subagent" => Kind::Agent,
        TOOL => Kind::Question,
        name if name.starts_with(CHANNEL) => Kind::Channel,
        _ => hint.map_or(Kind::Other, hinted),
    }
}

fn hinted(hint: &Hint) -> Kind {
    match hint {
        Hint::Read => Kind::Read,
        Hint::Edit | Hint::Delete | Hint::Move => Kind::Edit,
        Hint::Search => Kind::Search,
        Hint::Execute => Kind::Run,
        Hint::Fetch => Kind::Fetch,
        Hint::Think | Hint::SwitchMode | Hint::Other(_) => Kind::Other,
    }
}
