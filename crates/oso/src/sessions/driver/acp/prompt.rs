//! A turn of an ACP session: the prompt that starts it, the cancel that stops it, and the answer
//! to the prompt, which is its end (ADR 0341).
//!
//! Must not depend on: threads or the UI; plain functions over a parsed value.

use serde_json::{Value, json};

use super::fields::{Raw, raw, string};
use super::{line, name, request_line};

/// How a turn ended.
#[derive(Clone, Debug, PartialEq)]
pub struct Ended {
    pub why: Stop,
    pub tokens: Option<Tokens>,
    pub meta: Option<Raw>,
}

/// Why a turn ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    /// The agent had no more to say.
    Done,
    /// By a cancel, or by a permission refused.
    Cancelled,
    MaxTokens,
    MaxRequests,
    Refused,
    /// For a reason not known here, empty when it gives none.
    Other(String),
}

/// The tokens a turn used, as the agent counts them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tokens {
    pub input: Option<u64>,
    pub output: Option<u64>,
    pub thought: Option<u64>,
    pub cache_read: Option<u64>,
    pub cache_written: Option<u64>,
    pub total: Option<u64>,
}

/// The line that sends `text` to `session` as the person's message.
pub fn prompt(request: u64, session: &str, text: &str) -> String {
    request_line(request, "session/prompt", &said(session, text))
}

/// The line that starts a turn of `session` with no message: the agent goes on with what it has.
pub fn empty(request: u64, session: &str) -> String {
    let params = json!({ "sessionId": session, "prompt": [] });
    request_line(request, "session/prompt", &params)
}

/// The parameters of a message of the person's.
pub(in crate::sessions::driver) fn said(session: &str, text: &str) -> Value {
    json!({ "sessionId": session, "prompt": [{ "type": "text", "text": text }] })
}

/// The line that stops the turn of `session`. It is no request: the prompt's answer says that
/// the turn ended.
pub fn cancel(session: &str) -> String {
    line(&json!({
        "jsonrpc": "2.0",
        "method": "session/cancel",
        "params": { "sessionId": session },
    }))
}

/// What a prompt's result says of its turn. One that is no object ended all the same.
pub fn ended(result: &Value) -> Ended {
    let none = serde_json::Map::new();
    let result = result.as_object().unwrap_or(&none);
    let usage = result.get("usage").and_then(Value::as_object);
    Ended {
        why: match string(result, "stopReason").unwrap_or_default() {
            "end_turn" => Stop::Done,
            "cancelled" => Stop::Cancelled,
            "max_tokens" => Stop::MaxTokens,
            "max_turn_requests" => Stop::MaxRequests,
            "refusal" => Stop::Refused,
            other => Stop::Other(name(other)),
        },
        tokens: usage.map(|usage| {
            let count = |key: &str| usage.get(key).and_then(Value::as_u64);
            Tokens {
                input: count("inputTokens"),
                output: count("outputTokens"),
                thought: count("thoughtTokens"),
                cache_read: count("cachedReadTokens"),
                cache_written: count("cachedWriteTokens"),
                total: count("totalTokens"),
            }
        }),
        meta: raw(result, "_meta"),
    }
}
