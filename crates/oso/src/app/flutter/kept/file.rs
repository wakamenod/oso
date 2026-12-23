//! What is kept for each package, in `flutter/projects` in the per-user state directory
//! (ADR 0343): the first line its version and its last clear of every package, then one JSON
//! object a line, a package's, the last used first.
//!
//! Must not depend on: the UI or the prompt; `kept`'s thread reads and writes it.
//!
//! - It is read and replaced as `sessions` is, with `sessions::record`'s helpers: only in a
//!   private directory, a regular file of this user's with one name, at most [`MAX_BYTES`],
//!   replaced whole through a `.part` of mode `0600`.
//! - A line that holds no whole package, or one that would not be written, is left out, and only
//!   how many were is logged. A file that may not be read, or of another version, is never
//!   replaced, not even by a clear.
//! - A write reads the file first and merges it, under `projects.lock`, so that no instance loses
//!   another's or brings back what one cleared.

use std::fmt::Write as _;
use std::io;
use std::path::Path;
use std::time::Duration;

use oso_platform::privacy::PrivateDir;
use serde_json::{Value, json};

use super::entries::{Arguments, At, Chosen, Entries, Entry, Package};
use crate::app::agent::sites::FLUTTER_PROJECTS;
use crate::sessions::record::{lock_file, read_file, replace_file};

/// The directory under the state directory, and the file's name in it, as the agent channel's
/// list of files it never opens names them.
pub(super) const DIRECTORY: &str = FLUTTER_PROJECTS.directory;
const FILE: &str = FLUTTER_PROJECTS.file;
/// Where a write goes first, so that the file is whole or not there.
const PART: &str = FLUTTER_PROJECTS.part;
/// Held while a write reads, merges and replaces the file; it holds nothing.
const LOCK: &str = "projects.lock";
/// The most bytes read or written of the file.
pub(super) const MAX_BYTES: u64 = 1024 * 1024;
const VERSION: u64 = 1;
/// How long a write waits for another instance's.
const LOCK_WAIT: Duration = Duration::from_millis(500);

/// What a write takes out of the file too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Clears {
    Nothing,
    Package(Package),
    Everything,
}

/// What the file in `directory`, the state directory's `flutter/`, holds: nothing if there is
/// none.
///
/// # Errors
///
/// If it may not be read, with no word of what it holds.
pub(super) fn read(directory: &Path) -> io::Result<Entries> {
    match read_file(directory, FILE, MAX_BYTES)? {
        Some(bytes) => parse(&bytes),
        None => Ok(Entries::default()),
    }
}

/// Merges `ours` with what the file in `directory`, made private if it is missing, holds, less
/// what each of `clears` says, and replaces it with that, which it gives.
///
/// # Errors
///
/// If the file may not be read or replaced, or, as `WouldBlock`, another instance holds it.
pub(super) fn write(directory: &Path, ours: &Entries, clears: &[Clears]) -> io::Result<Entries> {
    let private = PrivateDir::open(directory)?;
    let _lock = lock_file(&private, LOCK, LOCK_WAIT)?;
    let theirs = read(directory)?;
    let mut merged = ours.clone();
    for clears in clears {
        match clears {
            Clears::Nothing => {}
            Clears::Package(package) => merged.clear_of(&theirs, Some(package)),
            Clears::Everything => merged.clear_of(&theirs, None),
        }
    }
    merged.merge(&theirs);
    replace_file(&private, FILE, PART, &text(&merged))?;
    Ok(merged)
}

/// The file's text of `entries`, at most [`MAX_BYTES`]: the least recently used that do not fit
/// go. Arguments kept in memory only are written as none.
fn text(entries: &Entries) -> String {
    let mut text = json!({ "version": VERSION, "cleared": entries.cleared }).to_string();
    text.push('\n');
    let most = usize::try_from(MAX_BYTES).unwrap_or(usize::MAX);
    for entry in &entries.entries {
        let line = line(entry).to_string();
        if text.len() + line.len() + 1 > most {
            break;
        }
        let _ = writeln!(text, "{line}");
    }
    text
}

fn line(entry: &Entry) -> Value {
    let mut line = json!({
        "root": entry.package.root,
        "package": entry.package.path,
        "used": entry.used,
        "cleared": entry.cleared,
    });
    if let Some(At { value, at }) = &entry.device {
        line["device"] = json!({ "id": value.id, "name": value.name, "at": at });
    }
    if let Some(At { value, at }) = &entry.arguments {
        let words: &[String] = if value.memory_only { &[] } else { &value.words };
        line["arguments"] = json!({ "words": words, "at": at });
    }
    line
}

/// What the file's bytes hold.
fn parse(bytes: &[u8]) -> io::Result<Entries> {
    let mut lines = (bytes.split(|&b| b == b'\n'))
        .filter(|line| !line.iter().all(u8::is_ascii_whitespace))
        .peekable();
    let head = (lines.peek()).and_then(|line| serde_json::from_slice::<Value>(line).ok());
    let mut cleared = 0;
    match head.as_ref().and_then(|head| head.get("version")) {
        Some(version) if version.as_u64() == Some(VERSION) => {
            cleared = (head.as_ref())
                .and_then(|head| head.get("cleared")?.as_u64())
                .unwrap_or(0);
            lines.next();
        }
        Some(_) => return Err(io::Error::other("it is another version's")),
        // A corrupt head is a bad line, as any.
        None => {}
    }
    let mut bad = 0;
    let mut entries = Vec::new();
    for line in lines {
        match parse_line(line).filter(Entry::may_be_kept) {
            Some(entry) => entries.push(entry),
            None => bad += 1,
        }
    }
    if bad > 0 {
        log::warn!("left out {bad} lines of what is kept for Flutter's projects");
    }
    Ok(Entries::read(cleared, entries))
}

/// The package a line holds, if all of it is as written here.
fn parse_line(line: &[u8]) -> Option<Entry> {
    let value: Value = serde_json::from_slice(line).ok()?;
    let text = |value: &Value, key: &str| Some(value.get(key)?.as_str()?.to_owned());
    let stamp = |value: &Value, key: &str| value.get(key)?.as_u64();
    let device = match value.get("device") {
        Some(device) => Some(At {
            value: Chosen {
                id: text(device, "id")?,
                name: text(device, "name")?,
            },
            at: stamp(device, "at")?,
        }),
        None => None,
    };
    let arguments = match value.get("arguments") {
        Some(arguments) => {
            let words = arguments.get("words")?.as_array()?.iter();
            Some(At {
                value: Arguments {
                    words: words
                        .map(|word| word.as_str().map(str::to_owned))
                        .collect::<Option<_>>()?,
                    memory_only: false,
                    yanked: false,
                },
                at: stamp(arguments, "at")?,
            })
        }
        None => None,
    };
    Some(Entry {
        package: Package {
            root: text(&value, "root")?,
            path: text(&value, "package")?,
        },
        used: stamp(&value, "used")?,
        cleared: stamp(&value, "cleared")?,
        device,
        arguments,
    })
}

// The private directory these tests use is a Unix one.
#[cfg(all(test, unix))]
pub(super) mod tests;
