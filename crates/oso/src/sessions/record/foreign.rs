//! The lines of the sessions' record that name a driver this oso does not know (ADR 0341,
//! step 4): a newer oso's sessions, which this one leaves alone. Each is kept as it stands and
//! written back byte for byte, so that the newer oso finds it again.
//!
//! Must not depend on: threads, the UI or `app`; plain functions over lines.
//!
//! - A line is foreign if its `driver` is there and is not one this oso knows, whatever its
//!   value is, and its id is a session's. Nothing else of it is judged: a newer oso may write
//!   what this one cannot read.
//! - It is never taken for a session: it is not listed, resumed or archived here.

use std::path::PathBuf;

use serde_json::{Map, Value};

use crate::sessions::driver::Driver;
use crate::sessions::identity::SessionId;

/// The longest driver's name that is said.
const MAX_SAID: usize = 16;

/// The most drivers' names that are said.
const MAX_NAMED: usize = 3;

/// A session of a driver this oso does not know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Foreign {
    pub id: SessionId,
    /// Its driver's name, if it is a short, plain word, which may be said.
    pub driver: Option<String>,
    pub archived: bool,
    /// Where it runs, if its line gives an absolute path: a worktree that holds it is not removed.
    pub directory: Option<PathBuf>,
    /// When it last changed, as the record's other lines say it; 0 if it does not read.
    pub changed: u64,
    /// Its line, as it stands in the file.
    pub(super) line: String,
}

/// Whether `object`, a line's, names a driver this oso does not know.
pub(super) fn is_foreign(object: &Map<String, Value>) -> bool {
    Driver::of(object.get("driver")).is_none()
}

/// The foreign session of `line`, whose `object` [`is_foreign`]; `None` if its id is none.
pub(super) fn parse(object: &Map<String, Value>, line: &[u8]) -> Option<Foreign> {
    Some(Foreign {
        id: SessionId::parse(object.get("id")?.as_str()?)?,
        driver: (object.get("driver").and_then(Value::as_str))
            .filter(|name| is_plain(name))
            .map(str::to_owned),
        archived: object.get("archived").and_then(Value::as_bool) == Some(true),
        directory: (object.get("directory").and_then(Value::as_str))
            .map(PathBuf::from)
            .filter(|directory| directory.is_absolute()),
        changed: object.get("changed").and_then(Value::as_u64).unwrap_or(0),
        line: std::str::from_utf8(line).ok()?.to_owned(),
    })
}

/// Whether `name` may be said: a short word of lower-case letters, digits and dashes.
fn is_plain(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_SAID
        && (name.bytes()).all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// The drivers' `names` as they are said after a refusal or a count, each once: ` (opencode)`, or
/// nothing for none.
pub fn named<'a>(names: impl Iterator<Item = &'a str>) -> String {
    let mut names: Vec<&str> = names.collect();
    names.sort_unstable();
    names.dedup();
    match names.len() {
        0 => String::new(),
        n if n > MAX_NAMED => format!(" ({}, …)", names[..MAX_NAMED].join(", ")),
        _ => format!(" ({})", names.join(", ")),
    }
}

/// What oso says as it starts of the `foreign` sessions it leaves alone, archived ones aside;
/// `None` for none.
pub fn left_alone(foreign: &[Foreign]) -> Option<String> {
    let left: Vec<&Foreign> = foreign.iter().filter(|one| !one.archived).collect();
    let named = named(left.iter().filter_map(|one| one.driver.as_deref()));
    match left.len() {
        0 => None,
        1 => Some(format!(
            "1 session left alone: this oso does not know its driver{named}"
        )),
        n => Some(format!(
            "{n} sessions left alone: this oso does not know their drivers{named}"
        )),
    }
}

// Hosted sessions run on Unix only (ADR 0120), as the record's other tests say.
#[cfg(all(test, unix))]
mod tests;
