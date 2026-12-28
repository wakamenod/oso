//! The outside of the protocol's messages (ADR 0371): telling an adapter's apart, and the refusal
//! of what it asks.
//!
//! Must not depend on: `ask` or `answer`, threads or processes; this builds and reads values.

use oso_lsp::json::string;
use serde_json::{Value, json};

use crate::limits::{WORD_BYTES_MAX, WORDS_BYTES_MAX, shown};

/// A message from an adapter.
#[derive(Clone, PartialEq)]
pub enum Incoming {
    /// The answer to the request of oso's that had the number `seq`.
    Answer { seq: i64, outcome: Outcome },
    /// Something that happened. Its body is `Null` if it has none.
    Event { name: String, body: Value },
    /// A request, which is refused with [`refusal`].
    Request { seq: i64, command: String },
}

/// What an answer brought.
#[derive(Clone, PartialEq)]
pub enum Outcome {
    /// It was done. The body is `Null` if there is none.
    Done(Value),
    /// It failed, and why in the adapter's words, ready for a row.
    Failed(String),
}

/// A message that is none of the protocol's: the adapter is out of step, and the session ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotProtocol;

impl std::fmt::Display for NotProtocol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a message that is not the debug adapter protocol's")
    }
}

/// Tells `message` apart by its `type`.
///
/// # Errors
///
/// [`NotProtocol`] for anything that is no answer, event or request with what each must have. An
/// adapter's own numbers are not looked at but for a request's, as some send 0 with every message.
pub fn classify(message: Value) -> Result<Incoming, NotProtocol> {
    let Value::Object(mut fields) = message else {
        return Err(NotProtocol);
    };
    let body = fields.remove("body").unwrap_or(Value::Null);
    let number = |name: &str| fields.get(name).and_then(Value::as_i64).ok_or(NotProtocol);
    let word = |name: &str| {
        (fields.get(name).and_then(Value::as_str))
            .filter(|word| word.len() <= WORD_BYTES_MAX)
            .map(str::to_owned)
            .ok_or(NotProtocol)
    };
    match fields.get("type").and_then(Value::as_str) {
        Some("response") => {
            let done = fields.get("success").and_then(Value::as_bool);
            let outcome = if done.ok_or(NotProtocol)? {
                Outcome::Done(body)
            } else {
                let short = fields.get("message").and_then(Value::as_str);
                Outcome::Failed(why(&body, short))
            };
            Ok(Incoming::Answer {
                seq: number("request_seq")?,
                outcome,
            })
        }
        Some("event") => Ok(Incoming::Event {
            name: word("event")?,
            body,
        }),
        Some("request") => Ok(Incoming::Request {
            seq: number("seq")?,
            command: word("command")?,
        }),
        _ => Err(NotProtocol),
    }
}

/// Why a request failed: the text of the error in the body, or the short word beside it. The text's
/// `{name}`s stay as they are, but for those that the error says how to fill.
fn why(body: &Value, short: Option<&str>) -> String {
    let error = &body["error"];
    // Cut before it is looked through, as what is shown is shorter.
    let Some(format) = string(&error["format"], WORDS_BYTES_MAX) else {
        return shown(short.unwrap_or("no reason given"), WORDS_BYTES_MAX);
    };
    let mut out = String::new();
    let mut rest = format;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        rest = &rest[open..];
        let Some(close) = rest.find('}') else { break };
        let filled = string(&error["variables"][&rest[1..close]], WORDS_BYTES_MAX);
        out.push_str(filled.unwrap_or(&rest[..=close]));
        rest = &rest[close + 1..];
        if out.len() > WORDS_BYTES_MAX {
            break;
        }
    }
    out.push_str(rest);
    shown(&out, WORDS_BYTES_MAX)
}

/// The answer to the request `seq` of an adapter: no. `own` is this message's number.
pub fn refusal(own: i64, seq: i64, command: &str) -> Vec<u8> {
    json!({
        "seq": own,
        "type": "response",
        "request_seq": seq,
        "success": false,
        "command": command,
        "message": "oso does not do this",
    })
    .to_string()
    .into_bytes()
}

#[cfg(test)]
mod tests;
