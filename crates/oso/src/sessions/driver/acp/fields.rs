//! The fields of an ACP message, each read within its limit: text that is cut and says so, ids
//! taken whole or not at all, and lists that count what they leave out (ADR 0341).
//!
//! Must not depend on: the other files of `acp` but for its limits; plain functions over a
//! parsed value.

use std::io::{self, Write};

use serde_json::{Map, Value};

use super::{MAX_ID, MAX_NAME};

/// The most of a title, a description or an error kept, in bytes.
pub const MAX_FIELD: usize = 16 << 10;
/// The most of a path or an address kept, in bytes.
pub const MAX_PATH: usize = 4096;
/// The longest value kept as it came, as JSON, in bytes.
pub const MAX_RAW: usize = 64 << 10;

/// Text within a limit.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Text {
    pub text: String,
    /// It was longer, and only its start is here.
    pub cut: bool,
}

impl Text {
    pub fn new(text: &str, max: usize) -> Self {
        let cut = text.len() > max;
        let end = if cut {
            text.floor_char_boundary(max)
        } else {
            text.len()
        };
        Self {
            text: text[..end].to_owned(),
            cut,
        }
    }
}

/// A value kept as it came, such as a tool's input.
#[derive(Clone, Debug, PartialEq)]
pub enum Raw {
    Whole(Value),
    /// Longer than [`MAX_RAW`] as JSON: it was given, and is not kept.
    TooLong,
}

impl Raw {
    pub fn value(&self) -> Option<&Value> {
        match self {
            Self::Whole(value) => Some(value),
            Self::TooLong => None,
        }
    }
}

/// The first items of a list, and how many more it had that were not read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct List<T> {
    pub read: Vec<T>,
    pub unread: usize,
}

impl<T> Default for List<T> {
    fn default() -> Self {
        Self {
            read: Vec::new(),
            unread: 0,
        }
    }
}

/// What an update says of a field that keeps its value unless told otherwise.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Change<T> {
    /// It says nothing.
    #[default]
    Same,
    Cleared,
    To(T),
}

/// What `object` says of the field `key`: `null` clears it, and one that is absent, or that
/// `read` cannot read, keeps its value.
pub(super) fn change<T>(
    object: &Map<String, Value>,
    key: &str,
    read: impl FnOnce() -> Option<T>,
) -> Change<T> {
    match object.get(key) {
        Some(Value::Null) => Change::Cleared,
        _ => read().map_or(Change::Same, Change::To),
    }
}

/// A kind, a type or a name, cut to [`MAX_NAME`].
pub(super) fn name(text: &str) -> String {
    text[..text.floor_char_boundary(MAX_NAME)].to_owned()
}

pub(in crate::sessions::driver) fn string<'a>(
    object: &'a Map<String, Value>,
    key: &str,
) -> Option<&'a str> {
    object.get(key).and_then(Value::as_str)
}

pub(in crate::sessions::driver) fn text(
    object: &Map<String, Value>,
    key: &str,
    max: usize,
) -> Option<Text> {
    string(object, key).map(|text| Text::new(text, max))
}

/// `id`, if it can be sent back and shown: printable ASCII, not empty, at most [`MAX_ID`].
pub(super) fn usable(id: &str) -> Option<&str> {
    let fits = !id.is_empty() && id.len() <= MAX_ID;
    (fits && id.bytes().all(|byte| (b' '..=b'~').contains(&byte))).then_some(id)
}

pub(in crate::sessions::driver) fn id(object: &Map<String, Value>, key: &str) -> Option<String> {
    string(object, key).and_then(usable).map(str::to_owned)
}

/// A value kept as it came; `null` is none.
pub(in crate::sessions::driver) fn raw(object: &Map<String, Value>, key: &str) -> Option<Raw> {
    let value = object.get(key).filter(|value| !value.is_null())?;
    Some(if fits(value, MAX_RAW) {
        Raw::Whole(value.clone())
    } else {
        Raw::TooLong
    })
}

/// The first `max` items of a list that `read` can read, `None` when it is no list.
pub(super) fn list<T>(
    object: &Map<String, Value>,
    key: &str,
    max: usize,
    read: impl Fn(&Map<String, Value>) -> Option<T>,
) -> Option<List<T>> {
    let items = object.get(key)?.as_array()?;
    let mut kept = Vec::new();
    for item in items {
        if kept.len() == max {
            break;
        }
        kept.extend(item.as_object().and_then(&read));
    }
    Some(List {
        unread: items.len() - kept.len(),
        read: kept,
    })
}

/// Whether `value` is at most `max` bytes as JSON, measured by a writer that stops there.
fn fits(value: &Value, max: usize) -> bool {
    struct Left(usize);
    impl Write for Left {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0 = (self.0.checked_sub(bytes.len())).ok_or(io::ErrorKind::WriteZero)?;
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    serde_json::to_writer(Left(max), value).is_ok()
}
