//! The breakpoints' file (ADR 0371), `oso/breakpoints` in the per-user state directory: a first line that says
//! its form, then one JSON object a line: a path, when its breakpoints last changed in milliseconds since the
//! epoch, and each as its line's number, a mark made from the line's text, and its condition if it has one. No text
//! of any file; a condition is what the person typed.
//!
//! Must not depend on: the editor's state, the UI thread or a debugger.
//!
//! - It is read and written as the recent files' file is, with the sessions record's helpers: only if the
//!   directory is private and the file a regular one of this user's with one name, of at most [`MAX_BYTES`].
//!   Two instances that write at once wait for each other.
//! - **A later form is neither read nor written,** so that nothing it holds is lost. The form goes up
//!   whenever leaving a part out would change what a breakpoint does. Every form keeps the first line as it is.
//! - **The second form has conditions,** and is written only if there is one: an oso that knows the first alone
//!   would have a program stop there each time.
//! - A write keeps what another instance wrote, the newest of each path. A file with no breakpoint left stays
//!   as an empty entry for [`EMPTY_FOR`], so that another instance does not bring its old ones back.
//! - Past the bounds the empty entries go first, then the file that changed longest ago.
//! - A path whose name may hold secrets is not written, and one read is judged again. Only how many lines
//!   were left out is logged, never a path.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use oso_core::buffer::{Condition, KeptLine};
use oso_core::editor::MAX_RECENT_PATH;
use oso_platform::privacy::PrivateDir;
use serde_json::{Value, json};

use crate::sessions::record;

const FILE: &str = "breakpoints";
const PART: &str = "breakpoints.part";
/// Held while the file is read and written. Empty.
const LOCK: &str = "breakpoints.lock";
/// How long a write waits for another oso's: well within the second that a quit waits for the writes.
const LOCK_WAIT: Duration = Duration::from_millis(500);
const MAX_BYTES: u64 = 256 * 1024;
/// The form written with no condition.
const PLAIN: u64 = 1;
/// The one written with some, and the latest one read.
const FORM: u64 = 2;
const MAX_FILES: usize = 200;
/// The most breakpoints of a file, as the editor has.
const MAX_LINES: usize = 1000;
const MAX_ALL: usize = 5000;
/// 30 days, in milliseconds.
const EMPTY_FOR: u64 = 30 * 24 * 60 * 60 * 1000;

/// A file's breakpoints; none if they were taken away.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Entry {
    pub path: PathBuf,
    pub at: u64,
    pub lines: Vec<KeptLine>,
}

/// What the file holds.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Held {
    Entries(Vec<Entry>),
    /// A newer oso wrote it.
    Later,
}

/// What the file in `directory` holds: nothing if there is none, and an error if it may not be read, which a
/// write must then not replace.
pub(super) fn read(directory: &Path) -> io::Result<Held> {
    let bytes = record::read_file(directory, FILE, MAX_BYTES)?;
    Ok(bytes.map_or_else(|| Held::Entries(Vec::new()), |bytes| parse(&bytes)))
}

fn parse(bytes: &[u8]) -> Held {
    let mut lines = bytes.split(|&byte| byte == b'\n');
    let form = (lines.next())
        .and_then(|line| serde_json::from_slice::<Value>(line).ok())
        .and_then(|first| first.get("form")?.as_u64());
    match form {
        Some(PLAIN | FORM) => {}
        Some(form) if form > FORM => return Held::Later,
        _ => {
            log::warn!("the breakpoints' file does not say its form: read as empty");
            return Held::Entries(Vec::new());
        }
    }
    let (mut entries, mut bad) = (Vec::new(), 0);
    for line in lines.filter(|line| !line.iter().all(u8::is_ascii_whitespace)) {
        match entry_of(line) {
            Some(entry) => entries.push(entry),
            None => bad += 1,
        }
    }
    if bad > 0 {
        log::warn!("left out {bad} lines of the breakpoints' file that hold no whole entry");
    }
    Held::Entries(entries)
}

/// The entry that a line holds. One bad breakpoint in it leaves out the whole file's, as what is left would
/// not be what the person set.
fn entry_of(line: &[u8]) -> Option<Entry> {
    let value: Value = serde_json::from_slice(line).ok()?;
    let path = PathBuf::from(value.get("path")?.as_str()?);
    let at = value.get("at")?.as_u64()?;
    let told = value.get("lines")?.as_array()?;
    if told.len() > MAX_LINES || !may_keep(&path) {
        return None;
    }
    let mut lines = (told.iter())
        .map(|line| {
            let (number, mark, condition) = match line.as_array()?.as_slice() {
                [number, mark] => (number, mark, None),
                [number, mark, typed] => (number, mark, Some(Condition::new(typed.as_str()?)?)),
                _ => return None,
            };
            let row = u32::try_from(number.as_u64()?).ok()?.checked_sub(1)?;
            let mark = match mark {
                Value::Null => None,
                mark => Some(u32::try_from(mark.as_u64()?).ok()?),
            };
            Some(KeptLine {
                row: row as usize,
                mark,
                condition,
            })
        })
        .collect::<Option<Vec<KeptLine>>>()?;
    lines.sort_unstable_by_key(|line| line.row);
    lines.dedup_by_key(|line| line.row);
    Some(Entry { path, at, lines })
}

/// Whether a file at `path` may be kept, by its name: as the recent files (ADR 0148).
fn may_keep(path: &Path) -> bool {
    path.to_str().is_some_and(|text| {
        path.is_absolute()
            && text.len() <= MAX_RECENT_PATH
            && !text.chars().any(char::is_control)
            && !oso_core::buffer::Buffer::name_may_hold_secrets(path)
    })
}

/// Writes `ours` in `directory`, with what another instance wrote there. Returns whether it was written:
/// not if a newer oso's file is there.
pub(super) fn write(directory: &Path, ours: Vec<Entry>, now: u64) -> io::Result<bool> {
    let private = PrivateDir::open(directory)?;
    let _held = record::lock_file(&private, LOCK, LOCK_WAIT)?;
    let Held::Entries(theirs) = read(directory)? else {
        return Ok(false);
    };
    let entries = to_keep(ours.into_iter().chain(theirs), now);
    let conditional = |entry: &Entry| entry.lines.iter().any(|line| line.condition.is_some());
    let form = if entries.iter().any(conditional) {
        FORM
    } else {
        PLAIN
    };
    let mut text = json!({ "form": form }).to_string() + "\n";
    let most = usize::try_from(MAX_BYTES).unwrap_or(usize::MAX);
    for entry in entries {
        let Some(line) = line_of(&entry) else {
            continue;
        };
        // One file with many long conditions takes no other's room.
        if text.len() + line.len() < most {
            text += &line;
            text.push('\n');
        }
    }
    record::replace_file(&private, FILE, PART, &text)?;
    Ok(true)
}

/// The newest entry of each path, in the order in which they are kept: those with breakpoints, the newest
/// first, then the empty ones that are not too old; within the bounds.
pub(super) fn to_keep(all: impl Iterator<Item = Entry>, now: u64) -> Vec<Entry> {
    let mut newest: HashMap<PathBuf, Entry> = HashMap::new();
    for entry in all.filter(|entry| may_keep(&entry.path)) {
        match newest.get(&entry.path) {
            Some(kept) if kept.at >= entry.at => {}
            _ => drop(newest.insert(entry.path.clone(), entry)),
        }
    }
    let mut kept: Vec<Entry> = (newest.into_values())
        .filter(|entry| !entry.lines.is_empty() || now.saturating_sub(entry.at) < EMPTY_FOR)
        .collect();
    kept.sort_by(|one, other| {
        (one.lines.is_empty().cmp(&other.lines.is_empty()))
            .then(other.at.cmp(&one.at))
            .then_with(|| one.path.cmp(&other.path))
    });
    kept.truncate(MAX_FILES);
    let mut all = 0;
    kept.retain(|entry| {
        let fits = all + entry.lines.len() <= MAX_ALL;
        all += if fits { entry.lines.len() } else { 0 };
        fits
    });
    kept
}

fn line_of(entry: &Entry) -> Option<String> {
    let lines: Vec<Value> = (entry.lines.iter())
        .map(|line| match &line.condition {
            Some(condition) => json!([line.row + 1, line.mark, condition.as_str()]),
            None => json!([line.row + 1, line.mark]),
        })
        .collect();
    Some(json!({ "path": entry.path.to_str()?, "at": entry.at, "lines": lines }).to_string())
}

#[cfg(all(test, unix))]
pub(super) mod tests;
