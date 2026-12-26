//! One line of `claude -p --output-format stream-json --verbose --include-partial-messages
//! --replay-user-messages` read into what a native session shows (ADR 0165), and the line that
//! sends the person's message on its standard input.
//!
//! Must not depend on: threads, files or the UI; plain functions over a line's bytes.
//!
//! - Only a small, named set of fields is read; every other field is ignored, so a field the
//!   CLI adds changes nothing. A line that is not one JSON object, or nests deeper than
//!   `serde_json`'s limit, is [`Event::Unreadable`]; a type or subtype not known here is
//!   [`Event::Other`], which shows nothing.
//! - A line is at most [`MAX_LINE`](crate::sessions::driver::event::MAX_LINE) bytes; the reader that splits the stream drops longer ones
//!   as unreadable. Each text kept is cut to its own limit, so what an event holds is bounded
//!   whatever the line.
//! - Of the control protocol, the requests oso writes and the answers to them are `control`'s
//!   (tier 2, step 2c), and the CLI's requests, their cancels and oso's answers `permission`'s
//!   (ADR 0195). A line of Claude Code's transcript of a conversation, read for a
//!   session's earlier turns, is `transcript`'s (step 5).
//! - `messages` reads the messages' bodies, `tools` a tool call's input, `plan` what a
//!   plan's block shows, `request` what a request's block does (ADR 0182),
//!   `questions` what a question's asks, `control` the control protocol's lines, `permission`
//!   the stdio route's requests and answers (ADR 0195), `slash` the slash commands
//!   listed, `status_line` what the status line reads of the answers (part 3a), `todo` the
//!   to-do tools' input and results (part 3e), `remote` what the stream says of Remote
//!   Control (ADR 0181), `peer` a message from another session (ADR 0200), `side` a side
//!   question's lines (ADR 0239) and `images` the pictures messages bring (ADR 0231): with this file
//!   and `transcript`, the only places
//!   that touch JSON.

pub mod control;
pub mod images;
mod messages;
pub mod peer;
pub mod permission;
pub mod plan;
pub mod questions;
pub mod remote;
pub mod request;
pub mod side;
pub mod slash;
pub mod status_line;
pub mod todo;
pub mod tools;
pub mod transcript;
pub mod usage_report;

use serde_json::{Map, Value};

use crate::sessions::driver::Wrote;
use crate::sessions::driver::event::{
    Event, MAX_NAME, MAX_TEXT,
    call::Refused,
    session::{Child, Ready},
    turn::{Compacted, Status},
};
pub(crate) use crate::sessions::native::capped;
use messages::{assistant, local_command, partial, rate_limit, turn_ended, user};

/// What [`whole`] gives for a field longer than [`MAX_NAME`]: no name's (part 3a).
pub const TOO_LONG: &str = "\u{fffd}";

/// What one line says that no other driver's could: an event's [`Event::Claude`].
#[derive(Clone, Debug, PartialEq)]
pub enum Own {
    /// `rate_limit_event`.
    RateLimit(RateLimit),
    /// `control_response`: the CLI's answer to a request oso wrote (step 2c).
    Answer(Box<control::Answer>),
    /// `system/control_request_progress`: where oso's request `id`, a side question, is
    /// (ADR 0239).
    Progress { id: u64, progress: side::Progress },
    /// `system/bridge_state`: where Remote Control's connection is (ADR 0181).
    Connection(remote::Connection),
    /// `command_lifecycle`: where a message with an id of its own is in the CLI's queue
    /// (ADR 0181).
    Lifecycle(remote::Lifecycle),
    /// `prompt_suggestion`: what the person might send next, once a turn ended (part 3f), cut
    /// to [`MAX_NAME`]; never empty.
    Suggestion(String),
}

/// What `system/init` says that no other driver does.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Init {
    pub permission_mode: String,
    pub capabilities: Vec<String>,
    /// The slash commands' names, and those only a terminal's TUI runs (step 2d).
    pub slash_commands: Vec<String>,
    pub terminal_commands: Vec<String>,
}

/// The command the CLI ran itself, such as `model` or `effort`, whose turn a `result` ends (part
/// 3c). Claude's only: no other driver has one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalCommand {
    /// Its name, cut to [`MAX_NAME`].
    pub name: String,
    /// The first line of its reply, cut to [`MAX_NAME`].
    pub reply: String,
    /// It ran to its end with no error, whether or not its turn was interrupted.
    pub went: bool,
}

/// What `rate_limit_event` says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RateLimit {
    pub status: String,
    pub kind: String,
    /// When the window resets, in seconds since the epoch.
    pub resets_at: Option<u64>,
    /// How much of the window is used, from 0 to 1, where it says.
    pub utilization: Option<f64>,
}

/// The line that sends `text` as the person's message, ending in `\n`.
pub fn user_message(text: &str) -> String {
    message_line(text, None)
}

/// As [`user_message`], for the turn under way: the CLI gives it to the model after the current
/// tool calls, or if the turn ends before, starts the next one with it (ADR 0303). It says what it
/// did with it by `id`: several it read at once come back as one text.
pub fn steering_message(text: &str, id: &str) -> String {
    message_line(text, Some(id))
}

fn message_line(text: &str, steers: Option<&str>) -> String {
    let mut message = serde_json::json!({
        "type": "user",
        "message": { "role": "user", "content": text },
    });
    if let Some(id) = steers {
        message["priority"] = "next".into();
        message["uuid"] = id.into();
    }
    let mut line = message.to_string();
    line.push('\n');
    line
}

/// What `line`, one oso wrote, is.
#[cfg_attr(not(unix), allow(dead_code, reason = "hosts run on Unix only"))]
pub fn wrote(line: &[u8]) -> Wrote {
    let Ok(line) = serde_json::from_slice::<Value>(line) else {
        return Wrote::Other;
    };
    let text = |value: Option<&Value>| value.and_then(Value::as_str).map(str::to_owned);
    match line.get("type").and_then(Value::as_str) {
        Some("user") => Wrote::Message,
        Some("control_response") => {
            let id = text(line.get("response").and_then(|it| it.get("request_id")));
            id.map_or(Wrote::Other, Wrote::Answer)
        }
        Some("control_request") => (text(line.get("request_id")))
            .and_then(|id| control::id_of(&id))
            .map_or(Wrote::Other, Wrote::Request),
        _ => Wrote::Other,
    }
}

/// The text and the id of `line`, one oso wrote, if it is a [`steering_message`].
#[cfg_attr(not(unix), allow(dead_code, reason = "hosts run on Unix only"))]
pub fn steered(line: &[u8]) -> Option<(String, String)> {
    let line = serde_json::from_slice::<Value>(line).ok()?;
    let text = |value: &Value| value.as_str().map(str::to_owned);
    if line.get("type")? != "user" || line.get("priority")? != "next" {
        return None;
    }
    Some((
        text(line.get("message")?.get("content")?)?,
        text(line.get("uuid")?)?,
    ))
}

/// What `line`, one line of the stream without its `\n`, says.
pub fn parse(line: &[u8]) -> Event {
    let Ok(Value::Object(object)) = serde_json::from_slice::<Value>(line) else {
        return Event::Unreadable { bytes: line.len() };
    };
    let kind = string(&object, "type");
    match kind.as_str() {
        "system" => system(&object),
        "stream_event" => partial(&object).map_or_else(|| other(&object), Event::Partial),
        "assistant" => assistant(&object).map_or_else(|| other(&object), Event::Message),
        "user" => match user(&object) {
            Some(message) => Event::User {
                message,
                origin: remote::origin(&object),
            },
            None => other(&object),
        },
        "result" => Event::TurnEnded {
            turn: turn_ended(&object),
            local: local_command(&object),
        },
        "rate_limit_event" => Event::Claude(Own::RateLimit(rate_limit(&object))),
        "control_response" => control::answer(&object).map_or_else(
            || other(&object),
            |own| Event::Claude(Own::Answer(Box::new(own))),
        ),
        "control_request" => permission::request(object).map_or(Event::RequestUnread, |request| {
            Event::Request(Box::new(request))
        }),
        "control_cancel_request" => Event::Cancel(permission::cancel(&object)),
        "command_lifecycle" => remote::lifecycle(&object)
            .map_or_else(|| other(&object), |own| Event::Claude(Own::Lifecycle(own))),
        "prompt_suggestion" => Some(string(&object, "suggestion"))
            .filter(|text| !text.trim().is_empty())
            .map_or_else(|| other(&object), |own| Event::Claude(Own::Suggestion(own))),
        _ => other(&object),
    }
}

fn other(object: &Map<String, Value>) -> Event {
    let kind = string(object, "type");
    let subtype = string(object, "subtype");
    Event::Other(if subtype.is_empty() {
        kind
    } else {
        format!("{kind}/{subtype}")
    })
}

fn system(object: &Map<String, Value>) -> Event {
    match string(object, "subtype").as_str() {
        "init" => Event::Ready {
            ready: Ready {
                conversation: string(object, "session_id"),
                directory: text(object, "cwd", MAX_TEXT).0,
                model: whole(object, "model"),
                version: string(object, "claude_code_version"),
                took: messages::took(object),
            },
            init: Init {
                permission_mode: whole(object, "permissionMode"),
                capabilities: object
                    .get("capabilities")
                    .and_then(Value::as_array)
                    .map(|names| {
                        names
                            .iter()
                            .filter_map(Value::as_str)
                            .take(256)
                            .map(name)
                            .collect()
                    })
                    .unwrap_or_default(),
                slash_commands: slash::names(object, "slash_commands"),
                terminal_commands: slash::names(object, "terminal_slash_commands"),
            },
        },
        "status" => Event::Status {
            status: status_of(object),
            mode: Some(whole(object, "permissionMode")).filter(|mode| !mode.is_empty()),
        },
        "compact_boundary" => {
            let meta = object.get("compact_metadata").and_then(Value::as_object);
            let number = |key| meta.and_then(|meta| meta.get(key)).and_then(Value::as_u64);
            Event::Compacted(Compacted {
                pre_tokens: number("pre_tokens"),
                post_tokens: number("post_tokens"),
                uuid: Some(string(object, "uuid")).filter(|id| !id.is_empty()),
            })
        }
        "bridge_state" => remote::connection(object)
            .map_or_else(|| other(object), |own| Event::Claude(Own::Connection(own))),
        "control_request_progress" => side::progress(object).map_or_else(
            || other(object),
            |(id, progress)| Event::Claude(Own::Progress { id, progress }),
        ),
        "permission_denied" => Event::Denied(Refused {
            tool_use_id: string(object, "tool_use_id"),
            message: text(object, "message", MAX_TEXT).0,
        }),
        "background_tasks_changed" => match object.get("tasks").and_then(Value::as_array) {
            Some(tasks) => Event::Background { tasks: tasks.len() },
            None => other(object),
        },
        "task_started" | "task_progress" | "task_updated" | "task_notification" => {
            Event::Child(Child {
                call: Some(string(object, "tool_use_id")).filter(|id| !id.is_empty()),
                doing: Some(text(object, "description", MAX_NAME * 4).0)
                    .filter(|text| !text.is_empty()),
                over: string(object, "subtype") == "task_notification",
            })
        }
        _ => other(object),
    }
}

fn status_of(object: &Map<String, Value>) -> Status {
    match object.get("status").and_then(Value::as_str) {
        Some("requesting") => Status::Requesting,
        Some("compacting") => Status::Compacting,
        _ => match object.get("compact_result").and_then(Value::as_str) {
            Some(outcome) => Status::Compacted {
                ok: outcome == "success",
            },
            None => Status::Other,
        },
    }
}

/// A short string field, cut to [`MAX_NAME`]; empty when absent or not a string.
pub(crate) fn string(object: &Map<String, Value>, key: &str) -> String {
    object
        .get(key)
        .and_then(Value::as_str)
        .map(name)
        .unwrap_or_default()
}

/// A short string field, whole, or empty when absent or not a string: one longer than
/// [`MAX_NAME`] is [`TOO_LONG`], so that what is shown of it is never a part that could read
/// as the whole, and a reader can tell it was given (part 3a).
pub(crate) fn whole(object: &Map<String, Value>, key: &str) -> String {
    match object.get(key).and_then(Value::as_str) {
        Some(text) if text.len() > MAX_NAME => TOO_LONG.to_owned(),
        Some(text) => text.to_owned(),
        None => String::new(),
    }
}

pub(crate) fn name(text: &str) -> String {
    capped(text, MAX_NAME).0.to_owned()
}

/// A text field cut to `max`, and whether it was cut.
pub(crate) fn text(object: &Map<String, Value>, key: &str, max: usize) -> (String, bool) {
    let (text, cut) = capped(object.get(key).and_then(Value::as_str).unwrap_or(""), max);
    (text.to_owned(), cut)
}
