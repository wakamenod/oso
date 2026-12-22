//! ACP's handshake (ADR 0341, section 4): `initialize` with what oso offers, a session made,
//! loaded or resumed, and what the agent answers.
//!
//! Must not depend on: threads, processes or the UI; plain functions over a parsed value.
//!
//! - oso offers forms and compaction updates, and what an agent's driver adds in `_meta`. It
//!   offers no file system and no terminal, so the agent does its own work.
//! - A session is opened with no MCP server: the driver names oso's in the agent's own
//!   configuration (section 7).

use serde_json::{Map, Value, json};

use super::fields::{List, MAX_FIELD, Raw, Text, id, list, raw, text};
use super::options::{self, ConfigOption};
use super::{MAX_NAME, request_line};

/// The protocol's version oso speaks. The agent may answer with another, which ends the start.
pub const PROTOCOL: u64 = 1;
/// The most ways to sign in read.
pub const MAX_LOGINS: usize = 16;

/// What the agent says of itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Agent {
    pub protocol: Option<u64>,
    pub name: Text,
    pub version: Text,
    /// `session/load`, `session/resume`, `session/fork` and `session/close` are served.
    pub load: bool,
    pub resume: bool,
    pub fork: bool,
    pub close: bool,
    /// A prompt may hold pictures.
    pub images: bool,
    pub logins: List<Login>,
    /// What it adds to its answer, and to its capabilities, outside the protocol.
    pub meta: Option<Raw>,
    pub capabilities_meta: Option<Raw>,
}

/// A way to sign in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Login {
    pub id: String,
    pub name: Text,
    pub description: Text,
}

/// A session made, loaded or resumed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Opened {
    /// Its id, which only a new one's answer must give.
    pub session: Option<String>,
    /// Its options, if the answer lists them.
    pub options: Option<List<ConfigOption>>,
}

/// How a session is opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Open<'a> {
    New,
    /// The one of this id, its earlier turns sent again as updates.
    Load(&'a str),
    /// The one of this id, with nothing sent again.
    Resume(&'a str),
}

/// The line of `initialize`, oso's `version` and `meta` in it.
pub fn initialize(request: u64, version: &str, meta: Option<&Value>) -> String {
    let mut offered = json!({
        "elicitation": { "form": {} },
        "session": { "compaction": {} },
    });
    if let Some(meta) = meta {
        offered["_meta"] = meta.clone();
    }
    request_line(
        request,
        "initialize",
        &json!({
            "protocolVersion": PROTOCOL,
            "clientInfo": { "name": "oso", "version": version },
            "clientCapabilities": offered,
        }),
    )
}

/// The line that opens a session in the directory `cwd`.
pub fn open(request: u64, open: Open<'_>, cwd: &str) -> String {
    let mut params = json!({ "cwd": cwd, "mcpServers": [] });
    let method = match open {
        Open::New => "session/new",
        Open::Load(session) => {
            params["sessionId"] = session.into();
            "session/load"
        }
        Open::Resume(session) => {
            params["sessionId"] = session.into();
            "session/resume"
        }
    };
    request_line(request, method, &params)
}

/// What `initialize`'s result says; `None` when it is no object.
pub fn agent(result: &Value) -> Option<Agent> {
    let result = result.as_object()?;
    let none = Map::new();
    let within = |object: &Map<String, Value>, key: &str| {
        (object.get(key).and_then(Value::as_object).cloned()).unwrap_or_default()
    };
    let info = (result.get("agentInfo").and_then(Value::as_object)).unwrap_or(&none);
    let able = (result.get("agentCapabilities").and_then(Value::as_object)).unwrap_or(&none);
    let sessions = within(able, "sessionCapabilities");
    let flag = |object: &Map<String, Value>, key| object.get(key) == Some(&Value::Bool(true));
    // Each is an object, empty for now, where it is served.
    let served = |key: &str| sessions.get(key).is_some_and(Value::is_object);
    Some(Agent {
        protocol: result.get("protocolVersion").and_then(Value::as_u64),
        name: text(info, "name", MAX_NAME).unwrap_or_default(),
        version: text(info, "version", MAX_NAME).unwrap_or_default(),
        load: flag(able, "loadSession"),
        resume: served("resume"),
        fork: served("fork"),
        close: served("close"),
        images: flag(&within(able, "promptCapabilities"), "image"),
        logins: list(result, "authMethods", MAX_LOGINS, |login| {
            Some(Login {
                id: id(login, "id")?,
                name: text(login, "name", MAX_NAME).unwrap_or_default(),
                description: text(login, "description", MAX_FIELD).unwrap_or_default(),
            })
        })
        .unwrap_or_default(),
        meta: raw(result, "_meta"),
        capabilities_meta: raw(able, "_meta"),
    })
}

/// What the result of opening a session says; `None` when it is no object. A session loaded or
/// resumed may be answered with `null`.
pub fn opened(result: &Value) -> Option<Opened> {
    if result.is_null() {
        return Some(Opened::default());
    }
    let result = result.as_object()?;
    Some(Opened {
        session: id(result, "sessionId"),
        options: options::read(result),
    })
}
