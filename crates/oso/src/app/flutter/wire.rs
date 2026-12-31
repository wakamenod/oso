//! The protocol that `flutter daemon` and `flutter run --machine` speak on their standard streams
//! (ADR 0343): lines taken out of the bytes as they come, what a line says, and the requests
//! oso writes. What a device or an emulator is, as the daemon tells of it, is read here too.
//!
//! Must not depend on: processes, threads or the editor; these are functions over bytes.
//!
//! - All of it is outside text. A line is at most [`MAX_LINE`] bytes: a longer one is dropped up
//!   to its end, and only counted. A message is a line that is a JSON array of one object, within
//!   `oso-lsp`'s bounds on JSON; any other line is the tool's own words, never a message.
//! - What is read of a message is cut or refused by size: a device's id goes back to the tool
//!   as an argument, so one that is not plain leaves its device out.
//! - No text of the tool's reaches the log, nor `Debug`, which gives sizes.

use std::fmt;

use oso_lsp::json;
use serde_json::{Value, json};

use crate::git::printable;
use crate::sessions::spaces::stored::is_plain;

/// The most bytes of a line.
pub(super) const MAX_LINE: usize = 4 * 1024 * 1024;
/// The most devices, and the most emulators, taken from one list.
pub(super) const MAX_LISTED: usize = 256;
/// The most bytes of a device's or an emulator's id, and characters of its name.
pub(super) const MAX_NAME: usize = 256;
/// The most characters of a platform's name.
const MAX_PLATFORM: usize = 64;
/// The most bytes of an event's or a request's name.
const MAX_METHOD: usize = 256;
/// The most characters of an error said.
const MAX_ERROR: usize = 300;

/// Lines out of bytes that come in pieces.
#[derive(Default)]
pub(super) struct Lines {
    /// The start of the line under way, at most [`MAX_LINE`] bytes.
    part: Vec<u8>,
    /// The line under way is too long: what comes of it is dropped.
    dropping: bool,
    /// How many lines were too long.
    dropped: usize,
}

impl Lines {
    /// Takes the next `piece` and hands `each` the lines it ends, without their ends.
    pub(super) fn feed(&mut self, piece: &[u8], mut each: impl FnMut(&[u8])) {
        let mut rest = piece;
        while let Some(end) = rest.iter().position(|&byte| byte == b'\n') {
            self.take(&rest[..end]);
            rest = &rest[end + 1..];
            if !std::mem::take(&mut self.dropping) {
                each(self.part.strip_suffix(b"\r").unwrap_or(&self.part));
            }
            self.part.clear();
        }
        self.take(rest);
    }

    /// Adds `bytes` to the line under way, or drops it whole once it is too long.
    fn take(&mut self, bytes: &[u8]) {
        if self.dropping {
            return;
        }
        if self.part.len() + bytes.len() > MAX_LINE {
            self.dropping = true;
            self.dropped += 1;
            self.part = Vec::new();
            return;
        }
        self.part.extend_from_slice(bytes);
    }

    /// The last line, which nothing ended, if there is one, once no more bytes come.
    pub(super) fn rest(&mut self) -> Option<Vec<u8>> {
        let rest = std::mem::take(&mut self.part);
        (!rest.is_empty()).then_some(rest)
    }

    /// How many lines were too long since this was last asked.
    pub(super) fn take_dropped(&mut self) -> usize {
        std::mem::take(&mut self.dropped)
    }
}

/// What a line says.
#[derive(Clone, PartialEq)]
pub(super) enum Said {
    /// Something happened, as `device.added`.
    Event { name: String, params: Value },
    /// The answer to the request of this number: what it gives, or why not, cleaned.
    Answer {
        id: u64,
        result: Result<Value, String>,
    },
    /// Not a message, or one that this protocol does not have: the tool's own words, as they came.
    Words,
}

impl fmt::Debug for Said {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Event { name, .. } => write!(f, "Event({} bytes of name)", name.len()),
            Self::Answer { id, result } => write!(f, "Answer({id}, ok: {})", result.is_ok()),
            Self::Words => f.write_str("Words"),
        }
    }
}

/// What `line` says.
pub(super) fn read(line: &[u8]) -> Said {
    message(line).unwrap_or(Said::Words)
}

fn message(line: &[u8]) -> Option<Said> {
    let line = line.trim_ascii();
    // Looked at before it is parsed: most lines are words.
    if !(line.starts_with(b"[{") && line.ends_with(b"}]")) {
        return None;
    }
    let Value::Array(items) = json::parse(line).ok()? else {
        return None;
    };
    let [Value::Object(mut message)] = <[Value; 1]>::try_from(items).ok()? else {
        return None;
    };
    if let Some(name) = message.get("event") {
        let name = name.as_str().filter(|name| name.len() <= MAX_METHOD)?;
        return Some(Said::Event {
            name: name.to_owned(),
            params: message.remove("params").unwrap_or_default(),
        });
    }
    // A request of the tool's own has a method, and oso answers none.
    if message.contains_key("method") {
        return None;
    }
    let id = message.get("id")?.as_u64()?;
    let result = match message.remove("error") {
        Some(error) => Err(match error.as_str() {
            Some(error) => printable(first_line(error).unwrap_or_default(), MAX_ERROR),
            None => "it gave an error".to_owned(),
        }),
        None => Ok(message.remove("result").unwrap_or_default()),
    };
    Some(Said::Answer { id, result })
}

/// The first line of `text` that is not blank, trimmed: what is said of a reason that has more.
pub(super) fn first_line(text: &str) -> Option<&str> {
    text.lines().map(str::trim).find(|line| !line.is_empty())
}

/// The line that asks for `method` with `params`, as the request `id`.
pub(super) fn request(id: u64, method: &str, params: Option<Value>) -> Vec<u8> {
    let mut request = json!({ "id": id, "method": method });
    if let Some(params) = params {
        request["params"] = params;
    }
    format!("[{request}]\n").into_bytes()
}

/// A device an app can run on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Device {
    pub(in crate::app) id: String,
    pub(in crate::app) name: String,
    pub(in crate::app) platform: String,
    /// The emulator it is, if it is one that `emulator.getEmulators` lists.
    pub(in crate::app) emulator: Option<String>,
}

/// An emulator that can be started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Emulator {
    pub(in crate::app) id: String,
    pub(in crate::app) name: String,
    pub(in crate::app) platform: String,
}

/// Whether `id` may be kept and given to the tool as an argument: plain, not empty, not too long,
/// and not read as an option.
pub(super) fn is_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= MAX_NAME && !id.starts_with('-') && id.chars().all(is_plain)
}

/// The string at `key` as it is shown, at most `max` characters.
fn shown(value: &Value, key: &str, max: usize) -> Option<String> {
    let text = value.get(key)?.as_str()?.trim();
    (!text.is_empty()).then(|| printable(text, max))
}

/// The id at `key`, if it may be one.
fn id_at(value: &Value, key: &str) -> Option<String> {
    let id = value.get(key)?.as_str()?;
    is_id(id).then(|| id.to_owned())
}

/// The device `value` tells of, if it has an id oso takes.
pub(super) fn device(value: &Value) -> Option<Device> {
    let id = id_at(value, "id")?;
    Some(Device {
        name: shown(value, "name", MAX_NAME).unwrap_or_else(|| id.clone()),
        platform: shown(value, "platform", MAX_PLATFORM).unwrap_or_default(),
        emulator: id_at(value, "emulatorId"),
        id,
    })
}

/// The emulator `value` tells of, if it has an id oso takes.
pub(super) fn emulator(value: &Value) -> Option<Emulator> {
    let id = id_at(value, "id")?;
    Some(Emulator {
        name: shown(value, "name", MAX_NAME).unwrap_or_else(|| id.clone()),
        platform: shown(value, "platformType", MAX_PLATFORM).unwrap_or_default(),
        id,
    })
}

/// What `one` reads of each item of the list `value`, at most [`MAX_LISTED`] items looked at.
pub(super) fn listed<T>(value: &Value, one: impl Fn(&Value) -> Option<T>) -> Vec<T> {
    let items = json::array(value, MAX_LISTED).unwrap_or_default();
    items.iter().filter_map(one).collect()
}

#[cfg(test)]
mod tests;
