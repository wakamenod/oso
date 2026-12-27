//! What a line that oso wrote to an ACP agent says, for the oso that takes the agent over and reads it back
//! from the session's host (ADR 0341, step 7.4).
//!
//! Must not depend on: threads, files, processes or the UI; plain functions over a line's bytes.
//!
//! - Only what [`super`]'s own functions write is read: a line of any other form is [`Written::Other`], which
//!   changes nothing that is remembered.

#[cfg(test)]
mod tests;

use serde_json::{Map, Value};

use super::connection::Sent;
use super::fields::{id, string};
use super::{Id, MAX_LINE};

/// What oso wrote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Written {
    /// Its request of this number, but one that opens a session, and the person's message in it: a prompt's,
    /// or one of the agent's own requests' that takes one as a prompt does.
    Request {
        number: u64,
        what: Sent,
        text: Option<String>,
    },
    /// Its request of this number that opens a session.
    Open(Opening),
    /// The answer to the agent's request `id`, with the option it chose, if it chose one.
    Answer {
        id: Id,
        option: Option<String>,
    },
    /// The cancel of this session's turn.
    Cancel(String),
    Other,
}

/// A request that opens a session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opening {
    pub number: u64,
    /// Whether it asks for the conversation's earlier turns.
    pub loads: bool,
    /// The conversation there is already, if it is not a new one.
    pub session: Option<String>,
    pub directory: String,
}

/// What `line`, one oso wrote, says.
pub fn written(line: &[u8]) -> Written {
    if line.len() > MAX_LINE {
        return Written::Other;
    }
    let Ok(Value::Object(line)) = serde_json::from_slice::<Value>(line) else {
        return Written::Other;
    };
    let none = Map::new();
    let object = |key: &str| line.get(key).and_then(Value::as_object).unwrap_or(&none);
    let Some(method) = line.get("method").and_then(Value::as_str) else {
        let Some(id) = line.get("id").and_then(Id::read) else {
            return Written::Other;
        };
        let outcome = object("result").get("outcome").and_then(Value::as_object);
        return Written::Answer {
            id,
            option: outcome.and_then(|outcome| string(outcome, "optionId").map(str::to_owned)),
        };
    };
    let params = object("params");
    match line.get("id") {
        None if method == "session/cancel" => {
            id(params, "sessionId").map_or(Written::Other, Written::Cancel)
        }
        Some(number) => number.as_u64().map_or(Written::Other, |number| {
            let what = asks(method);
            if what == Sent::Open {
                return Written::Open(Opening {
                    number,
                    loads: method == "session/load",
                    session: id(params, "sessionId"),
                    directory: string(params, "cwd").unwrap_or_default().to_owned(),
                });
            }
            let takes_one = matches!(what, Sent::Prompt | Sent::Other);
            let text = takes_one.then(|| said(params)).flatten();
            Written::Request { number, what, text }
        }),
        None => Written::Other,
    }
}

/// What a request of this method asks for.
fn asks(method: &str) -> Sent {
    match method {
        "initialize" => Sent::Initialize,
        "session/new" | "session/load" | "session/resume" => Sent::Open,
        "session/prompt" => Sent::Prompt,
        "session/set_config_option" => Sent::Set,
        _ => Sent::Other,
    }
}

/// The text of the message that a prompt's `params` hold; `None` for an empty prompt.
fn said(params: &Map<String, Value>) -> Option<String> {
    let block = params.get("prompt")?.as_array()?.first()?.as_object()?;
    string(block, "text").map(str::to_owned)
}
