//! One line of the Agent Client Protocol, version 1, read into what it says, and the lines oso
//! writes: JSON-RPC 2.0, a message a line, on an agent's standard input and output (ADR 0341).
//! It follows the protocol's schema as released in `schema-v1.39.1` (2026-12-22).
//!
//! Must not depend on: threads, files, processes or the UI; plain functions over a line's bytes.
//!
//! - Reading keeps no state. An answer carries only its request's id, so [`parse`] gives its
//!   result as it came, and the caller, who knows what it asked, reads it with
//!   [`handshake::agent`], [`handshake::opened`], [`options::changed`] or [`prompt::ended`]. A
//!   tool call's update says only what changed.
//! - Both sides number their requests from counters of their own, so the same id may be in use
//!   both ways. A line with a `method` is the agent's, one without it an answer to oso's.
//! - Only a small, named set of fields is read; every other one is ignored. A notification,
//!   an update or a value not known here is an `Other` with its name. A request not known here,
//!   or that cannot be read, is [`Line::Unserved`], for [`refuse`] to answer: oso offers no
//!   file system and no terminal, and leaves no request without an answer.
//! - A request whose id is `null`, or none that can be sent back, is refused under the id `null`,
//!   as JSON-RPC does. It is never served, as an answer to `null` could be to any such request.
//! - A line that is not one JSON object, is longer than [`MAX_LINE`], or nests deeper than
//!   `serde_json`'s limit is [`Line::Unreadable`]. No line ends a session.
//! - Text is cut to its limit and says so ([`Text`]). An id is taken whole or not at all, as a
//!   part of one could name something else.
//! - `connection` keeps what is remembered between lines, and answers each request once.
//! - `fields` holds the limits' readers, `handshake` `initialize` and the sessions' starts,
//!   `prompt` a turn's start, end and cancel, `update` what comes during it, `tools` a tool
//!   call, `options` the session's options and commands, `ask` a permission request and
//!   `form` a question's form. `written` reads back the lines oso wrote.

pub mod ask;
pub mod connection;
pub mod fields;
pub mod form;
#[cfg(test)]
pub(crate) mod fuzz_tests;
pub mod handshake;
pub mod options;
pub mod prompt;
#[cfg(test)]
pub(crate) mod tests;
pub mod tools;
pub mod update;
pub mod written;

use serde_json::{Map, Value, json};

use fields::{Raw, Text, name, raw, text};

/// The longest line read, in bytes: as much as a session's host passes on (ADR 0312).
pub const MAX_LINE: usize = 16 << 20;
/// The most of a message's text, a tool's output or one side of a diff kept, in bytes.
pub const MAX_TEXT: usize = 1 << 20;
/// The most of a name or a kind kept, in bytes.
pub const MAX_NAME: usize = 256;
/// The longest id taken, in bytes.
pub const MAX_ID: usize = 256;

/// JSON-RPC's code for a method that is not served.
const NO_METHOD: i64 = -32601;
/// JSON-RPC's code for a request that is not a valid one.
const BAD_REQUEST: i64 = -32600;
/// JSON-RPC's code for a request whose parameters cannot be read.
const BAD_PARAMS: i64 = -32602;

/// What one line says.
#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    /// `session/update`: something of a session changed.
    Update(Box<update::Notice>),
    /// `session/request_permission`: a tool call that would ask.
    Ask(Box<ask::Ask>),
    /// `elicitation/create`: a form for the person.
    Form(Box<form::Form>),
    /// `$/cancel_request`: the agent withdrew its request of that id.
    Withdrawn(Id),
    /// The answer to a request of oso's, `None` for one that names no id readably.
    Answer {
        id: Option<Id>,
        outcome: Result<Value, Failure>,
    },
    /// A request oso does not serve or cannot read: [`refuse`] answers it.
    Unserved { id: Id, method: String, why: Why },
    /// A message not known here: its method, empty when it has none, and its parameters, for
    /// the driver of the agent that sent it.
    Other {
        method: String,
        params: Map<String, Value>,
    },
    /// A line that is not one JSON object, or is too long: its length.
    Unreadable { bytes: usize },
}

/// Why a request is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// Its method is none that oso serves.
    Method,
    /// Its parameters cannot be read.
    Params,
    /// Its id is `null`, or none that can be sent back.
    Id,
}

/// A request's id, which its answer gives back as it came.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Id {
    Number(i64),
    Text(String),
    /// That of a request refused for its id ([`Why::Id`]); never read from an answer.
    Null,
}

impl Id {
    fn read(value: &Value) -> Option<Self> {
        match value {
            Value::Number(number) => number.as_i64().map(Self::Number),
            Value::String(text) => fields::usable(text).map(|text| Self::Text(text.to_owned())),
            _ => None,
        }
    }

    /// It as JSON, which tells the number 1 from the text `1`: a name for it, which
    /// [`Id::named`] reads.
    pub fn name(&self) -> String {
        self.value().to_string()
    }

    /// The id that `name` names.
    pub fn named(name: &str) -> Option<Self> {
        serde_json::from_str(name)
            .ok()
            .and_then(|id| Self::read(&id))
    }

    fn value(&self) -> Value {
        match self {
            Self::Number(number) => (*number).into(),
            Self::Text(text) => text.as_str().into(),
            Self::Null => Value::Null,
        }
    }
}

/// Why a request of oso's failed.
#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub code: Option<i64>,
    pub message: Text,
    pub data: Option<Raw>,
}

impl Failure {
    /// Whether the agent needs the person to sign in first.
    pub fn signed_out(&self) -> bool {
        self.code == Some(-32000)
    }
}

/// What `line`, one line of the stream without its `\n`, says.
pub fn parse(line: &[u8]) -> Line {
    let unreadable = Line::Unreadable { bytes: line.len() };
    if line.len() > MAX_LINE {
        return unreadable;
    }
    let Ok(Value::Object(mut object)) = serde_json::from_slice::<Value>(line) else {
        return unreadable;
    };
    let Some(method) = object.remove("method") else {
        return answer(object);
    };
    let method = method.as_str().unwrap_or_default();
    let params = match object.remove("params") {
        Some(Value::Object(params)) => params,
        _ => Map::new(),
    };
    match object.get("id") {
        Some(id) => match Id::read(id) {
            Some(id) => request(id, method, &params, line),
            None => Line::Unserved {
                id: Id::Null,
                method: name(method),
                why: Why::Id,
            },
        },
        None => notification(method, params),
    }
}

fn request(id: Id, method: &str, params: &Map<String, Value>, line: &[u8]) -> Line {
    let unserved = |why| Line::Unserved {
        id: id.clone(),
        method: name(method),
        why,
    };
    match method {
        "session/request_permission" => ask::read(&id, params)
            .map_or_else(|| unserved(Why::Params), |ask| Line::Ask(Box::new(ask))),
        "elicitation/create" => form::read(&id, params, line)
            .map_or_else(|| unserved(Why::Params), |form| Line::Form(Box::new(form))),
        _ => unserved(Why::Method),
    }
}

fn notification(method: &str, params: Map<String, Value>) -> Line {
    let known = match method {
        "session/update" => update::notice(&params).map(|notice| Line::Update(Box::new(notice))),
        "$/cancel_request" => params
            .get("requestId")
            .and_then(Id::read)
            .map(Line::Withdrawn),
        _ => None,
    };
    known.unwrap_or_else(|| Line::Other {
        method: name(method),
        params,
    })
}

/// A line with no method: an answer, whose error counts when it has both.
fn answer(mut object: Map<String, Value>) -> Line {
    let outcome = match (object.remove("error"), object.remove("result")) {
        (None | Some(Value::Null), Some(result)) => Ok(result),
        (Some(error), _) => Err(failure(&error)),
        (None, None) => {
            return Line::Other {
                method: String::new(),
                params: object,
            };
        }
    };
    Line::Answer {
        id: object.get("id").and_then(Id::read),
        outcome,
    }
}

fn failure(error: &Value) -> Failure {
    let none = Map::new();
    let error = error.as_object().unwrap_or(&none);
    Failure {
        code: error.get("code").and_then(Value::as_i64),
        message: text(error, "message", fields::MAX_FIELD).unwrap_or_default(),
        data: raw(error, "data"),
    }
}

/// The line that refuses the agent's request `id`, of `method`, ending in `\n`.
pub fn refuse(id: &Id, method: &str, why: Why) -> String {
    let (code, message) = match why {
        Why::Method => (NO_METHOD, "Method not found"),
        Why::Params => (BAD_PARAMS, "Invalid params"),
        Why::Id => (BAD_REQUEST, "Invalid request"),
    };
    line(&json!({
        "jsonrpc": "2.0",
        "id": id.value(),
        "error": { "code": code, "message": format!("{message}: {method}") },
    }))
}

/// The line of oso's request `id`, ending in `\n`.
pub fn request_line(id: u64, method: &str, params: &Value) -> String {
    line(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))
}

/// The line that answers the agent's request `id` with `result`, ending in `\n`.
fn result_line(id: &Id, result: &Value) -> String {
    line(&json!({ "jsonrpc": "2.0", "id": id.value(), "result": result }))
}

/// JSON escapes every line break within `value`, so what is written is one line.
fn line(value: &Value) -> String {
    let mut line = value.to_string();
    line.push('\n');
    line
}
