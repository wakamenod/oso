//! opencode's extensions to ACP, as version 2.6 has them: its subagents' updates, a retry's
//! wait, a message into a running turn, and its sessions' ids (ADR 0341).
//!
//! Must not depend on: threads, processes or the UI; plain functions over what `acp` read.
//!
//! - A subagent's updates come as `opencode/session/child_update` only when oso offers
//!   [`offered`] in its handshake. Its permission requests come on the root session, and
//!   [`whose`] tells whose they are.
//! - A message that starts with `/` and a command's or a skill's name runs it, however much space is
//!   before it, as opencode trims a message first. It has no escape for one.
//! - A retry comes in the `_meta` of a `session_info_update`, or of a prompt's answer.

#[cfg(test)]
mod tests;

use serde_json::{Map, Value, json};

use crate::sessions::driver::acp::MAX_NAME;
use crate::sessions::driver::acp::fields::{MAX_FIELD, Raw, Text, id, string, text};
use crate::sessions::driver::acp::handshake::Agent;
use crate::sessions::driver::acp::prompt::said;
use crate::sessions::driver::acp::request_line;
use crate::sessions::driver::acp::update::{Update, update};

/// The method of a subagent's updates.
pub const CHILD_UPDATE: &str = "opencode/session/child_update";
/// The capability that asks for them.
const CHILD_UPDATES: &str = "opencode/child-session-updates";
/// The `_meta` key that says whose a tool call is.
const CHILD: &str = "opencode/child-session";
/// The `_meta` key of a retry.
const RETRY: &str = "opencode/retry";
/// The most letters and digits of a conversation's id after its prefix.
const MAX_CONVERSATION: usize = 64;

/// Why a text that opencode may run is not sent to it.
pub const MAY_RUN: &str = "opencode may run this as a command, as it begins with /";

/// Whether opencode may run a command when it is given `text` as a message: whether its first word
/// starts with `/`, as opencode trims it. Which names it has is not looked at, as they change.
pub fn reads_command(text: &str) -> bool {
    let space = |c: char| c.is_whitespace() || c == '\u{feff}';
    let name = text.trim_start_matches(space).strip_prefix('/');
    name.is_some_and(|name| name.starts_with(|c| !space(c)))
}

/// A subagent's session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Child {
    pub id: String,
    pub parent: String,
    /// How far below the root session it is, 1 for its own child.
    pub depth: Option<u64>,
    pub title: Option<Text>,
}

/// Whose a tool call is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Whose {
    /// The session's own.
    Own,
    Child(Child),
    /// What says it cannot be read: not to be shown as the session's own.
    Unknown,
}

/// What an `opencode/session/child_update` says.
#[derive(Clone, Debug, PartialEq)]
pub struct ChildUpdate {
    pub root: String,
    pub child: Child,
    pub event: ChildEvent,
}

/// What happened to a subagent.
#[derive(Clone, Debug, PartialEq)]
pub enum ChildEvent {
    /// Its session changed, as a `session/update` says it.
    Update(Update),
    Status {
        status: ChildStatus,
        error: Option<Text>,
    },
    Other(String),
}

/// Where a subagent is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChildStatus {
    Created,
    Running,
    Completed,
    Failed,
    Interrupted,
    Other(String),
}

/// A request to the model's provider that opencode will make again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Retry {
    Waiting {
        attempt: Option<u64>,
        /// When, as opencode writes the time.
        at: Text,
        why: Text,
    },
    /// The wait is over.
    Over,
}

/// What came of a message sent into a running turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Steered {
    /// The turn has it.
    Joined,
    /// No turn runs: it was not taken, and must go as a prompt.
    NoTurn,
    Other(String),
}

/// What oso adds to its capabilities for opencode.
pub fn offered() -> Value {
    json!({ CHILD_UPDATES: true })
}

/// Whether `agent` sends its subagents' updates.
pub fn sends_children(agent: &Agent) -> bool {
    let meta = agent.capabilities_meta.as_ref().and_then(Raw::value);
    meta.is_some_and(|meta| meta[CHILD_UPDATES] == true)
}

/// Whether `agent` takes a message into a running turn.
pub fn steers(agent: &Agent) -> bool {
    let meta = agent.meta.as_ref().and_then(Raw::value);
    meta.is_some_and(|meta| meta["steering"]["supported"] == true)
}

/// Whether `id` is a conversation's id as opencode makes them: the only ones oso keeps and
/// sends (section 8).
pub fn is_conversation(id: &str) -> bool {
    id.strip_prefix("ses_").is_some_and(|rest| {
        (1..=MAX_CONVERSATION).contains(&rest.len())
            && rest.bytes().all(|byte| byte.is_ascii_alphanumeric())
    })
}

/// The line that sends `words` into the turn that runs in `session`.
pub fn steer(request: u64, session: &str, words: &str) -> String {
    request_line(request, "_session/steering", &said(session, words))
}

/// What the result of [`steer`] says.
pub fn steered(result: &Value) -> Steered {
    match result["outcome"].as_str().unwrap_or_default() {
        "injected" => Steered::Joined,
        "promptRequired" => Steered::NoTurn,
        other => Steered::Other(short(other)),
    }
}

/// The parameters of a [`CHILD_UPDATE`]; `None` when they do not say whose it is.
pub fn child_update(params: &Map<String, Value>) -> Option<ChildUpdate> {
    Some(ChildUpdate {
        root: id(params, "rootSessionId")?,
        child: Child {
            id: id(params, "childSessionId")?,
            parent: id(params, "parentSessionId")?,
            depth: params.get("depth").and_then(Value::as_u64),
            title: text(params, "title", MAX_NAME),
        },
        event: event(params),
    })
}

fn event(params: &Map<String, Value>) -> ChildEvent {
    let kind = string(params, "type").unwrap_or_default();
    match (kind, params.get("update"), string(params, "status")) {
        ("update", Some(Value::Object(object)), _) => ChildEvent::Update(update(object)),
        ("status", _, Some(status)) => ChildEvent::Status {
            status: match status {
                "created" => ChildStatus::Created,
                "running" => ChildStatus::Running,
                "completed" => ChildStatus::Completed,
                "failed" => ChildStatus::Failed,
                "interrupted" => ChildStatus::Interrupted,
                other => ChildStatus::Other(short(other)),
            },
            error: (params.get("error").and_then(Value::as_object))
                .and_then(|error| text(error, "message", MAX_FIELD)),
        },
        _ => ChildEvent::Other(short(kind)),
    }
}

/// Whose the tool call with `meta` is.
pub fn whose(meta: Option<&Raw>) -> Whose {
    let Some(meta) = meta else {
        return Whose::Own;
    };
    let Some(value) = meta.value() else {
        return Whose::Unknown;
    };
    let Some(child) = value.get(CHILD) else {
        return Whose::Own;
    };
    let read = |child: &Map<String, Value>| {
        Some(Child {
            id: id(child, "id")?,
            parent: id(child, "parentID")?,
            depth: child.get("depth").and_then(Value::as_u64),
            title: text(child, "title", MAX_NAME),
        })
    };
    (child.as_object().and_then(read)).map_or(Whose::Unknown, Whose::Child)
}

/// What `meta` says of a retry, if it says anything.
pub fn retry(meta: &Raw) -> Option<Retry> {
    match meta.value()?.get(RETRY)? {
        Value::Null => Some(Retry::Over),
        Value::Object(retry) => Some(Retry::Waiting {
            attempt: retry.get("attempt").and_then(Value::as_u64),
            at: text(retry, "nextRetryAt", MAX_NAME).unwrap_or_default(),
            why: (retry.get("error").and_then(Value::as_object))
                .and_then(|error| text(error, "message", MAX_FIELD))
                .unwrap_or_default(),
        }),
        _ => None,
    }
}

fn short(text: &str) -> String {
    Text::new(text, MAX_NAME).text
}
