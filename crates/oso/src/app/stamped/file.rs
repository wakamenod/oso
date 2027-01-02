//! A history's file: the first line its version and its last clear, then one JSON object a
//! line, a choice's group, its text and when it was made, the newest first.
//!
//! Must not depend on: the UI, or what any one history is for; the history's thread reads and
//! writes it.
//!
//! - It is read and replaced as `sessions` is, with `sessions::record`'s helpers: only in a
//!   private directory, a regular file of this user's with one name, at most the store's bytes,
//!   replaced whole through a `.part` of mode `0600`.
//! - A line that holds no whole choice, or one the history would not keep, is left out, and
//!   only how many were is logged. A file that may not be read, or of another version, is never
//!   replaced, not even by a clear.
//! - A write reads the file first and merges it, under the store's lock, so that no instance
//!   loses another's choices or brings back what one cleared. Where the lock cannot be had at
//!   all, as on some file systems, it goes on without.

use std::fmt::Write as _;
use std::io;
use std::path::Path;
use std::time::Duration;

use oso_platform::privacy::PrivateDir;
use serde_json::{Value, json};

use super::{Entry, History, MAX_STAMP};
use crate::sessions::record::{lock_file, read_file, replace_file};

/// How long a write waits for another instance's.
const LOCK_WAIT: Duration = Duration::from_millis(500);

/// What the file in `directory` holds: nothing if there is none.
///
/// # Errors
///
/// If it may not be read, with no word of what it holds.
pub(in crate::app) fn read<E: Entry>(directory: &Path) -> io::Result<History<E>> {
    match read_file(directory, E::STORE.names.file, E::STORE.max_bytes)? {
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
pub(in crate::app) fn write<E: Entry>(
    directory: &Path,
    ours: &History<E>,
    clears: bool,
) -> io::Result<History<E>> {
    let names = E::STORE.names;
    let private = PrivateDir::open(directory)?;
    let _lock = lock_file(&private, E::STORE.lock, LOCK_WAIT)?;
    let theirs = read(directory)?;
    let mut merged = ours.clone();
    // A clear takes out all the file has, also what was stamped by a clock ahead.
    match clears {
        true => merged.clear_all_of(&theirs),
        false => merged.merge(&theirs),
    }
    replace_file(&private, names.file, names.part, &text(&merged))?;
    Ok(merged)
}

/// The file's text of `history`, at most its store's bytes: the oldest that do not fit go.
pub(in crate::app) fn text<E: Entry>(history: &History<E>) -> String {
    let (version, (group, said)) = (E::STORE.version, E::STORE.keys);
    let mut text = json!({ "version": version, "cleared": history.cleared() }).to_string();
    text.push('\n');
    let most = usize::try_from(E::STORE.max_bytes).unwrap_or(usize::MAX);
    for entry in &history.entries {
        let line = json!({ (group): entry.group(), (said): entry.text(), "at": entry.at() });
        let line = line.to_string();
        if text.len() + line.len() + 1 > most {
            break;
        }
        let _ = writeln!(text, "{line}");
    }
    text
}

/// The history in the file's bytes.
pub(in crate::app) fn parse<E: Entry>(bytes: &[u8]) -> io::Result<History<E>> {
    let mut lines = (bytes.split(|&b| b == b'\n'))
        .filter(|line| !line.iter().all(u8::is_ascii_whitespace))
        .peekable();
    let mut history = History::default();
    let head = (lines.peek()).and_then(|line| serde_json::from_slice::<Value>(line).ok());
    match head.as_ref().and_then(|head| head.get("version")) {
        Some(version) if version.as_u64() == Some(E::STORE.version) => {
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
        log::warn!("left out {bad} lines of the {}", E::STORE.called);
    }
    Ok(history)
}

/// The choice a line holds, if the history would keep it.
fn parse_line<E: Entry>(line: &[u8]) -> Option<E> {
    let (group, text) = E::STORE.keys;
    let value: Value = serde_json::from_slice(line).ok()?;
    let entry = E::new(
        value.get(group)?.as_str()?,
        value.get(text)?.as_str()?,
        value.get("at")?.as_u64()?,
    );
    entry.kept().then_some(entry)
}
