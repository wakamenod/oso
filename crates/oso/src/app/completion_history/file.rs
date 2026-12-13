//! The items the person chose from the completion popup, kept in `completion/completion-history`
//! in the per-user state directory (ADR 0295): the first line its version and its last clear,
//! then one JSON object a line, a choice's mode, its label and when it was made, the newest
//! first. Labels only: nothing else of an item, no file and no position.
//!
//! Must not depend on: the UI or the popup; the history's thread reads and writes it.
//!
//! - It is read and replaced as `sessions` is, with `sessions::record`'s helpers: only in a
//!   private directory, a regular file of this user's with one name, at most [`MAX_BYTES`],
//!   replaced whole through a `.part` of mode `0600`.
//! - A line that holds no whole choice, or one the history would not keep, is left out, and
//!   only how many were is logged. A file that may not be read, or of another version, is never
//!   replaced, not even by a clear.
//! - A write reads the file first and merges it, under `completion-history.lock`, so that no
//!   instance loses another's choices or brings back what one cleared. Where the lock cannot be
//!   had at all, as on some file systems, it goes on without.

use std::fmt::Write as _;
use std::io;
use std::path::Path;
use std::time::Duration;

use oso_platform::privacy::PrivateDir;
use serde_json::{Value, json};

use super::history::{Entry, History, MAX_STAMP};
use crate::app::agent::sites::COMPLETION_HISTORY;
use crate::sessions::record::{lock_file, read_file, replace_file};

/// The directory under the state directory, and the file's name in it, as the agent channel's
/// list of files it never opens names them.
pub(super) const DIRECTORY: &str = COMPLETION_HISTORY.directory;
const FILE: &str = COMPLETION_HISTORY.file;
/// Where a write goes first, so that the file is whole or not there.
const PART: &str = COMPLETION_HISTORY.part;
/// Held while a write reads, merges and replaces the file; it holds nothing.
const LOCK: &str = "completion-history.lock";
/// The most bytes read or written of the file: 64 modes of 100 choices of 128-byte labels fit.
pub(super) const MAX_BYTES: u64 = 1024 * 1024;
const VERSION: u64 = 1;
/// How long a write waits for another instance's.
const LOCK_WAIT: Duration = Duration::from_millis(500);

/// What the file in `directory`, the state directory's `completion/`, holds: nothing if there
/// is none.
///
/// # Errors
///
/// If it may not be read, with no word of what it holds.
pub(super) fn read(directory: &Path) -> io::Result<History> {
    match read_file(directory, FILE, MAX_BYTES)? {
        Some(bytes) => parse(&bytes),
        None => Ok(History::default()),
    }
}

/// Merges `ours` with what the file in `directory`, made private if it is missing, holds, and
/// replaces it with that, which it gives. `clears`: all the file holds goes too.
///
/// # Errors
///
/// If the file may not be read or replaced, or, as `WouldBlock`, another instance holds it.
pub(super) fn write(directory: &Path, ours: &History, clears: bool) -> io::Result<History> {
    let private = PrivateDir::open(directory)?;
    let _lock = lock_file(&private, LOCK, LOCK_WAIT)?;
    let theirs = read(directory)?;
    let mut merged = ours.clone();
    // A clear takes out all the file has, also what was stamped by a clock ahead.
    match clears {
        true => merged.clear_all_of(&theirs),
        false => merged.merge(&theirs),
    }
    replace_file(&private, FILE, PART, &text(&merged))?;
    Ok(merged)
}

/// The file's text of `history`, at most [`MAX_BYTES`]: the oldest that do not fit go.
fn text(history: &History) -> String {
    let mut text = json!({ "version": VERSION, "cleared": history.cleared() }).to_string();
    text.push('\n');
    let most = usize::try_from(MAX_BYTES).unwrap_or(usize::MAX);
    for entry in &history.entries {
        let line = json!({ "mode": &*entry.mode, "label": &*entry.label, "at": entry.at });
        let line = line.to_string();
        if text.len() + line.len() + 1 > most {
            break;
        }
        let _ = writeln!(text, "{line}");
    }
    text
}

/// The history in the file's bytes.
fn parse(bytes: &[u8]) -> io::Result<History> {
    let mut lines = (bytes.split(|&b| b == b'\n'))
        .filter(|line| !line.iter().all(u8::is_ascii_whitespace))
        .peekable();
    let mut history = History::default();
    let head = (lines.peek()).and_then(|line| serde_json::from_slice::<Value>(line).ok());
    match head.as_ref().and_then(|head| head.get("version")) {
        Some(version) if version.as_u64() == Some(VERSION) => {
            history.cleared = (head.as_ref())
                .and_then(|head| head.get("cleared")?.as_u64())
                .filter(|cleared| *cleared <= MAX_STAMP)
                .unwrap_or(0);
            lines.next();
        }
        Some(_) => return Err(io::Error::other("it is another version's")),
        // A corrupt head is a bad line, as any.
        None => {}
    }
    let mut bad = 0;
    for line in lines {
        match parse_line(line) {
            Some(entry) => history.entries.push(entry),
            None => bad += 1,
        }
    }
    let read = history.len();
    history.settle();
    bad += read - history.len();
    if bad > 0 {
        log::warn!("left out {bad} lines of the completion history");
    }
    Ok(history)
}

/// The choice a line holds, if the history would keep it.
fn parse_line(line: &[u8]) -> Option<Entry> {
    let value: Value = serde_json::from_slice(line).ok()?;
    let entry = Entry {
        mode: value.get("mode")?.as_str()?.into(),
        label: value.get("label")?.as_str()?.into(),
        at: value.get("at")?.as_u64()?,
    };
    entry.kept().then_some(entry)
}

// The private directory these tests use is a Unix one.
#[cfg(all(test, unix))]
mod tests;
