//! The lines of oso's plugin for opencode (ADR 0341, section 10), one JSON value each: what it
//! says of itself and of opencode's turns, and the one thing oso says to it.
//!
//! Must not depend on: sockets, threads or the UI; plain functions over a line.
//!
//! What a line says is the word of a process whose proof is made elsewhere. A project's own plugin
//! runs in that same process, so nothing here gives a permission.

#[cfg(test)]
mod tests;

use serde_json::{Map, Value, json};

use crate::sessions::driver::opencode::lines::is_conversation;

/// The version of the lines that oso reads.
const VERSION: u64 = 1;
/// The most sessions a first line may name as running.
const MAX_RUNNING: usize = 1024;
/// What the kinds of a turn's lines start with.
const TURN: &str = "session.execution.";

/// The plugin's first line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hello {
    /// Whether its hook on permissions stands.
    pub hook: bool,
    /// The sessions whose turn runs.
    pub running: Vec<String>,
}

/// Why a first line is not taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Its version is not the one oso reads.
    Version,
    /// It is not a first line of the plugin's.
    Unread,
}

/// A line after the first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    Started(String),
    Ended(String, How),
    /// Of no use to oso: a kind it does not know, as a later opencode may have, or a session whose
    /// id is not one of opencode's.
    Other,
}

/// How a turn ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    Succeeded,
    Failed,
    Interrupted,
    /// It is over, and nothing says how: it ended while no plugin listened.
    Unsaid,
}

/// Reads the plugin's first line.
///
/// # Errors
///
/// If it is of another version, or not such a line.
pub fn hello(text: &str) -> Result<Hello, Refused> {
    let line = object(text).ok_or(Refused::Unread)?;
    if line.get("oso").and_then(Value::as_u64) != Some(VERSION) {
        return Err(Refused::Version);
    }
    let hook = line.get("hook").and_then(Value::as_bool);
    let running = line.get("running").and_then(Value::as_array);
    let (Some(hook), Some(running)) = (hook, running) else {
        return Err(Refused::Unread);
    };
    if running.len() > MAX_RUNNING {
        return Err(Refused::Unread);
    }
    let running = (running.iter())
        .map(|id| id.as_str().and_then(conversation))
        .collect::<Option<_>>()
        .ok_or(Refused::Unread)?;
    Ok(Hello { hook, running })
}

/// Reads a line after the first; `None` when it is not a JSON object with a type, which ends the
/// connection.
pub fn line(text: &str) -> Option<Line> {
    let line = object(text)?;
    let kind = line.get("type")?.as_str()?;
    let session = (line.get("session").and_then(Value::as_str)).and_then(conversation);
    let Some(session) = session else {
        return Some(Line::Other);
    };
    Some(match (kind, kind.strip_prefix(TURN)) {
        ("idle", _) => Line::Ended(session, How::Unsaid),
        (_, Some("started")) => Line::Started(session),
        (_, Some("succeeded")) => Line::Ended(session, How::Succeeded),
        (_, Some("failed")) => Line::Ended(session, How::Failed),
        (_, Some("interrupted")) => Line::Ended(session, How::Interrupted),
        _ => Line::Other,
    })
}

/// The line that stops the turn of `session`, with its end; `None` when that is not an id of
/// opencode's.
pub fn interrupt(session: &str) -> Option<String> {
    is_conversation(session).then(|| format!("{}\n", json!({ "interrupt": session })))
}

fn object(text: &str) -> Option<Map<String, Value>> {
    match serde_json::from_str(text) {
        Ok(Value::Object(object)) => Some(object),
        _ => None,
    }
}

fn conversation(id: &str) -> Option<String> {
    is_conversation(id).then(|| id.to_owned())
}
