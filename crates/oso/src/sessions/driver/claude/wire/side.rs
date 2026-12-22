//! A side question's lines (ADR 0239): the `side_question` request oso writes, with the
//! exchanges before it in `history`, the CLI's `control_request_progress` about it, and what
//! its answer holds. The cancel is `control`'s, as any request's would be.
//!
//! Must not depend on: `rows`, threads or the UI; plain functions over a parsed line.
//!
//! - The question and the history are written as given: the caller bounds them.
//! - Of a progress line only its id, which must be oso's, its status and the API retry's
//!   attempt and limit are read.
//! - Of an answer only `response`, cut to [`MAX_ANSWER`], `synthetic`, and of
//!   `refusal_fallback` the two models' names, each whole or [`super::TOO_LONG`], and its
//!   `content`, the notice, cut to [`MAX_NOTICE`]. A body is a side question's only when it
//!   has `synthetic`, or `response` as a string or null: no other answer oso asks for has
//!   either.

use serde_json::{Map, Value};

use super::control::id_of;
use super::{MAX_NAME, capped, string, text, whole};

/// The most of an answer kept, in bytes.
pub const MAX_ANSWER: usize = 256 << 10;
/// The most of a fallback's notice kept, in bytes.
pub const MAX_NOTICE: usize = 4 * MAX_NAME;

/// An exchange sent back in `history`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Past<'a> {
    pub question: &'a str,
    pub response: &'a str,
    /// The notice of the model that answered in the session model's place, if one did.
    pub notice: Option<&'a str>,
}

/// What a side question's answer holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SideAnswer {
    /// Its text, cut to [`MAX_ANSWER`]; `None` when the CLI gave none.
    pub text: Option<String>,
    /// Whether the text was cut.
    pub cut: bool,
    /// The text is the CLI's own, not the model's: an API error, or a call to a tool.
    pub synthetic: bool,
    /// The model that answered in the session model's place after a refusal.
    pub fallback: Option<Fallback>,
}

/// A refusal's fallback, as the answer names it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Fallback {
    pub original_model: String,
    pub fallback_model: String,
    /// What the CLI says of it, sent back as the exchange's `fallback_notice`.
    pub notice: String,
}

/// Where a side question is, as a progress line says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    /// The CLI took it and started its call.
    Started,
    /// The API asked to wait, and the call is tried again: `attempt` of `max`, where given.
    Retry {
        attempt: Option<u64>,
        max: Option<u64>,
    },
    /// A status not known here.
    Other,
}

/// The body of a side question asking `question`, with `history` before it.
pub(super) fn body(question: &str, history: &[Past<'_>]) -> Value {
    let mut body = serde_json::json!({ "subtype": "side_question", "question": question });
    if !history.is_empty() {
        let history: Vec<Value> = history.iter().map(past).collect();
        body["history"] = Value::Array(history);
    }
    body
}

/// The line that asks `question` beside the conversation as request `id`, with the exchanges
/// `history` before it, oldest first, ending in `\n`.
pub fn request(id: u64, question: &str, history: &[Past<'_>]) -> String {
    super::control::line(id, &body(question, history))
}

fn past(past: &Past<'_>) -> Value {
    let mut value = serde_json::json!({ "question": past.question, "response": past.response });
    if let Some(notice) = past.notice {
        value["fallback_notice"] = Value::String(notice.to_owned());
    }
    value
}

/// What the answer's body `body` says, if it is a side question's.
pub(super) fn answer(body: &Map<String, Value>) -> Option<SideAnswer> {
    let response = body.get("response");
    let synthetic = body.get("synthetic").and_then(Value::as_bool);
    let shaped = synthetic.is_some() || matches!(response, Some(Value::String(_) | Value::Null));
    if !shaped {
        return None;
    }
    let (answer, cut) = match response.and_then(Value::as_str) {
        Some(response) => {
            let (kept, cut) = capped(response, MAX_ANSWER);
            (Some(kept.to_owned()), cut)
        }
        None => (None, false),
    };
    let fallback =
        (body.get("refusal_fallback").and_then(Value::as_object)).map(|fallback| Fallback {
            original_model: whole(fallback, "original_model"),
            fallback_model: whole(fallback, "fallback_model"),
            notice: text(fallback, "content", MAX_NOTICE).0,
        });
    Some(SideAnswer {
        text: answer,
        cut,
        synthetic: synthetic.unwrap_or(false),
        fallback,
    })
}

/// What a `system/control_request_progress` line, read into `object`, says of oso's request:
/// its id and the progress; `None` when it names no request of oso's.
pub(super) fn progress(object: &Map<String, Value>) -> Option<(u64, Progress)> {
    let id = id_of(&string(object, "request_id"))?;
    let number = |key| object.get(key).and_then(Value::as_u64);
    let progress = match string(object, "status").as_str() {
        "started" => Progress::Started,
        "api_retry" => Progress::Retry {
            attempt: number("attempt"),
            max: number("max_retries"),
        },
        _ => Progress::Other,
    };
    Some((id, progress))
}

#[cfg(test)]
mod tests;
