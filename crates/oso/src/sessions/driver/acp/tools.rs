//! A tool call of an ACP session, as it starts, changes and asks: its kind, title, places, input
//! and what it gave (ADR 0341).
//!
//! Must not depend on: `update`, threads or the UI; plain functions over a parsed value.
//!
//! - A field that is absent, or `null`, did not change; a list replaces the one before it.
//! - The input is kept as it came or said to be too long ([`Raw`]), never cut: what asks shows
//!   it, and part of a command must not pass for the whole.
//! - A kind is a hint of the agent's. One not known here is [`Kind::Other`], as `other` is.

use serde_json::{Map, Value};

use super::fields::{List, MAX_FIELD, MAX_PATH, Raw, Text, id, list, raw, string, text};
use super::{MAX_NAME, MAX_TEXT, name};

/// The most pieces of what a call gave that are read, its diffs among them.
pub const MAX_PIECES: usize = 256;
/// The most places of a call read.
pub const MAX_PLACES: usize = 256;
/// The most of a picture's base64 kept, in bytes: 20 MiB decoded.
pub const MAX_PICTURE: usize = (20 << 20) / 3 * 4;

/// A tool call, or what changed of one.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolCall {
    pub id: String,
    /// The tool's own name, which an agent may leave out.
    pub name: Option<Text>,
    pub title: Option<Text>,
    pub kind: Option<Kind>,
    pub status: Option<Status>,
    pub places: Option<List<Place>>,
    pub input: Option<Raw>,
    pub output: Option<Raw>,
    pub gave: Option<List<Piece>>,
    /// What the agent adds outside the protocol.
    pub meta: Option<Raw>,
}

/// What a tool does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Read,
    Edit,
    Delete,
    Move,
    Search,
    Execute,
    Think,
    Fetch,
    SwitchMode,
    Other(String),
}

/// Where a call is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Pending,
    Running,
    Completed,
    Failed,
    Other(String),
}

/// A file or a directory a call works on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub path: Text,
    pub line: Option<u64>,
}

/// A piece of what a call gave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Piece {
    Block(Block),
    Diff(Diff),
    /// Of a type not known here, a terminal's among them, as oso offers none.
    Other(String),
}

/// A change to a file: its text before, `None` for a new file, and after.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diff {
    pub path: Text,
    pub old: Option<Text>,
    pub new: Text,
}

/// A block of a message, or of what a call gave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Text(Text),
    Picture(Picture),
    /// A file or an address, named and not read.
    Link {
        uri: Text,
        name: Text,
    },
    /// A file's text, sent with the message; none for one of bytes.
    File {
        uri: Text,
        text: Option<Text>,
    },
    Other(String),
}

/// A picture, as it came.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    /// The type it says it is.
    pub mime: String,
    /// Its base64, not decoded; `None` for one longer than [`MAX_PICTURE`].
    pub base64: Option<String>,
}

/// A tool call's fields; `None` when it names no id that can be used.
pub(super) fn call(object: &Map<String, Value>) -> Option<ToolCall> {
    Some(ToolCall {
        id: id(object, "toolCallId")?,
        name: text(object, "name", MAX_NAME),
        title: text(object, "title", MAX_FIELD),
        kind: string(object, "kind").map(kind),
        status: string(object, "status").map(status),
        places: list(object, "locations", MAX_PLACES, |place| {
            Some(Place {
                path: text(place, "path", MAX_PATH)?,
                line: place.get("line").and_then(Value::as_u64),
            })
        }),
        input: raw(object, "rawInput"),
        output: raw(object, "rawOutput"),
        gave: list(object, "content", MAX_PIECES, |object| Some(piece(object))),
        meta: raw(object, "_meta"),
    })
}

fn kind(kind: &str) -> Kind {
    match kind {
        "read" => Kind::Read,
        "edit" => Kind::Edit,
        "delete" => Kind::Delete,
        "move" => Kind::Move,
        "search" => Kind::Search,
        "execute" => Kind::Execute,
        "think" => Kind::Think,
        "fetch" => Kind::Fetch,
        "switch_mode" => Kind::SwitchMode,
        other => Kind::Other(name(other)),
    }
}

fn status(status: &str) -> Status {
    match status {
        "pending" => Status::Pending,
        "in_progress" => Status::Running,
        "completed" => Status::Completed,
        "failed" => Status::Failed,
        other => Status::Other(name(other)),
    }
}

fn piece(object: &Map<String, Value>) -> Piece {
    let known = match string(object, "type") {
        Some("content") => (object.get("content").and_then(Value::as_object))
            .map(|content| Piece::Block(block(content))),
        Some("diff") => diff(object).map(Piece::Diff),
        _ => None,
    };
    known.unwrap_or_else(|| Piece::Other(name(string(object, "type").unwrap_or_default())))
}

fn diff(object: &Map<String, Value>) -> Option<Diff> {
    Some(Diff {
        path: text(object, "path", MAX_PATH)?,
        old: text(object, "oldText", MAX_TEXT),
        new: text(object, "newText", MAX_TEXT)?,
    })
}

/// A block; one of a known type that lacks what it needs is [`Block::Other`].
pub(super) fn block(object: &Map<String, Value>) -> Block {
    let kind = string(object, "type").unwrap_or_default();
    let known = match kind {
        "text" => text(object, "text", MAX_TEXT).map(Block::Text),
        "image" => string(object, "data").map(|data| {
            Block::Picture(Picture {
                mime: name(string(object, "mimeType").unwrap_or_default()),
                base64: (data.len() <= MAX_PICTURE).then(|| data.to_owned()),
            })
        }),
        "resource_link" => text(object, "uri", MAX_PATH).map(|uri| Block::Link {
            uri,
            name: text(object, "name", MAX_NAME).unwrap_or_default(),
        }),
        "resource" => (object.get("resource").and_then(Value::as_object)).and_then(|file| {
            Some(Block::File {
                uri: text(file, "uri", MAX_PATH)?,
                text: text(file, "text", MAX_TEXT),
            })
        }),
        _ => None,
    };
    known.unwrap_or_else(|| Block::Other(name(kind)))
}
