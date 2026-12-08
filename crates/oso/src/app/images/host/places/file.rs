//! The PDFs' saved places' file (ADR 0231, step 5c-2), `oso/pdf-places` in the per-user state
//! directory: one JSON object a line, a path, its page from 1, its fit, its scale where the fit
//! is one, its rotation in degrees and when it was noted, in milliseconds since the epoch. No
//! text of any file. It is read and written as the recent files' file is, with the sessions
//! record's helpers: only if the directory is private and the file a regular one of this
//! user's with one name, of at most [`MAX_BYTES`]; a write waits [`QUIET`] after the last
//! change, then replaces the file whole through a `.part` of mode `0600`, keeping what another
//! instance wrote, the newest of each path, at most [`MAX_PLACES`]. A line that holds no whole
//! entry, or a path the editor would not keep, is left out, and only how many were is logged.
//!
//! Must not depend on: the views or the UI thread.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::thread;
use std::time::Duration;

use oso_core::editor::MAX_RECENT_PATH;
use oso_platform::privacy::PrivateDir;
use serde_json::{Value, json};

use super::super::super::pages::{Fit, Place};

/// The file's name in its directory.
const FILE: &str = "pdf-places";
/// Where a write goes first, so that the file is whole or not there.
const PART: &str = "pdf-places.part";
/// The most bytes read or written of the file.
const MAX_BYTES: u64 = 256 * 1024;
/// The most files remembered, as Emacs's `save-place-limit`.
pub(super) const MAX_PLACES: usize = 400;
/// How long a write waits after the last change, so that a run of pages writes once.
const QUIET: Duration = Duration::from_secs(1);
/// The largest scale kept, in device pixels a point; a zoom stops far below it.
const MAX_SCALE: f64 = 1000.0;

/// A file's saved place, with when it was noted.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Entry {
    pub(super) path: PathBuf,
    pub(super) place: Place,
    pub(super) at: u64,
}

/// What goes to the writer.
pub(super) enum Job {
    /// The places as this instance knows them.
    Write(Vec<Entry>),
    /// Answer once what was handed over before is written.
    Flush(SyncSender<()>),
}

/// Starts reading the file in `directory`, and the thread that writes it: the read's answer
/// and the writer's queue, each if its thread started.
pub(super) fn start(directory: PathBuf) -> (Option<Receiver<Vec<Entry>>>, Option<Sender<Job>>) {
    let reading = directory.clone();
    let (sender, found) = mpsc::channel();
    let spawned = thread::Builder::new()
        .name("oso-pdf-places-read".into())
        .spawn(move || {
            let _ = sender.send(read(&reading));
        });
    let read = match spawned {
        Ok(_) => Some(found),
        Err(e) => {
            log::warn!("not reading the PDFs' places: {e}");
            None
        }
    };
    let (jobs, waiting) = mpsc::channel();
    let spawned = thread::Builder::new()
        .name("oso-pdf-places".into())
        .spawn(move || run(&directory, &waiting));
    let jobs = match spawned {
        Ok(_) => Some(jobs),
        Err(e) => {
            log::warn!("the PDFs' places will not be remembered: {e}");
            None
        }
    };
    (read, jobs)
}

/// Whether a file at `path` may be remembered: absolute, in UTF-8, of at most
/// [`MAX_RECENT_PATH`] bytes, with no control character and no name that may hold secrets, as
/// the recent files keep (ADR 0148).
pub(super) fn keeps(path: &Path) -> bool {
    path.to_str().is_some_and(|text| {
        path.is_absolute()
            && text.len() <= MAX_RECENT_PATH
            && !text.chars().any(char::is_control)
            && !oso_core::buffer::Buffer::name_may_hold_secrets(path)
    })
}

/// Drops all but the [`MAX_PLACES`] newest of `places`.
pub(super) fn keep_newest(places: &mut HashMap<PathBuf, Entry>) {
    if places.len() <= MAX_PLACES {
        return;
    }
    let mut ats: Vec<u64> = places.values().map(|entry| entry.at).collect();
    ats.sort_unstable_by(|a, b| b.cmp(a));
    let oldest_kept = ats[MAX_PLACES - 1];
    places.retain(|_, entry| entry.at >= oldest_kept);
}

/// The writer's thread: writes the newest places once [`QUIET`] has passed with no others, or
/// at once when asked to flush, until the app is gone.
fn run(directory: &Path, jobs: &Receiver<Job>) {
    let mut waiting: Option<Vec<Entry>> = None;
    loop {
        let job = if waiting.is_some() {
            match jobs.recv_timeout(QUIET) {
                Ok(job) => Some(job),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => {
                    write_waiting(directory, &mut waiting);
                    return;
                }
            }
        } else {
            match jobs.recv() {
                Ok(job) => Some(job),
                Err(_) => return,
            }
        };
        match job {
            Some(Job::Write(entries)) => waiting = Some(entries),
            Some(Job::Flush(done)) => {
                write_waiting(directory, &mut waiting);
                let _ = done.send(());
            }
            None => write_waiting(directory, &mut waiting),
        }
    }
}

/// Writes what waits, if anything does.
fn write_waiting(directory: &Path, waiting: &mut Option<Vec<Entry>>) {
    if let Some(entries) = waiting.take()
        && let Err(e) = write(directory, &entries)
    {
        log::warn!("could not remember the PDFs' places: {e}");
    }
}

/// What the file in `directory` remembers: nothing if there is none or it may not be read.
fn read(directory: &Path) -> Vec<Entry> {
    match read_checked(directory) {
        Ok(entries) => entries,
        Err(e) => {
            log::warn!("not reading the PDFs' places: {e}");
            Vec::new()
        }
    }
}

/// What the file in `directory` remembers: nothing if there is none, and an error if there is
/// one that may not be read, which a write must then not replace.
fn read_checked(directory: &Path) -> io::Result<Vec<Entry>> {
    let bytes = crate::sessions::record::read_file(directory, FILE, MAX_BYTES)?;
    Ok(bytes.map_or_else(Vec::new, |bytes| parse(&bytes)))
}

/// The entries in the file's bytes, each path once at its newest, the newest first, at most
/// [`MAX_PLACES`].
fn parse(bytes: &[u8]) -> Vec<Entry> {
    let mut entries = Vec::new();
    let mut bad = 0;
    for line in bytes.split(|&b| b == b'\n') {
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        match parse_line(line) {
            Some(entry) => entries.push(entry),
            None => bad += 1,
        }
    }
    if bad > 0 {
        log::warn!("left out {bad} lines of the PDFs' places that hold no whole entry");
    }
    newest_first(entries)
}

/// The entry a line holds, if the editor would keep its path and its place is whole.
fn parse_line(line: &[u8]) -> Option<Entry> {
    let value: Value = serde_json::from_slice(line).ok()?;
    let path = PathBuf::from(value.get("path")?.as_str()?);
    let page = u32::try_from(value.get("page")?.as_u64()?.checked_sub(1)?).ok()?;
    let fit = match value.get("fit")?.as_str()? {
        "page" => Fit::Page,
        "width" => Fit::Width,
        "height" => Fit::Height,
        "scale" => Fit::Scale(
            value
                .get("scale")?
                .as_f64()
                .filter(|scale| scale.is_finite() && *scale > 0.0 && *scale <= MAX_SCALE)?,
        ),
        _ => return None,
    };
    let turns = match value.get("rotation")?.as_u64()? {
        0 => 0,
        90 => 1,
        180 => 2,
        270 => 3,
        _ => return None,
    };
    let at = value.get("at")?.as_u64()?;
    keeps(&path).then_some(Entry {
        path,
        place: Place { page, fit, turns },
        at,
    })
}

/// `entries` with each path once, at its newest, the newest first, at most [`MAX_PLACES`].
fn newest_first(entries: Vec<Entry>) -> Vec<Entry> {
    let mut newest: HashMap<PathBuf, Entry> = HashMap::new();
    for entry in entries {
        match newest.get(&entry.path) {
            Some(kept) if kept.at >= entry.at => {}
            _ => {
                newest.insert(entry.path.clone(), entry);
            }
        }
    }
    let mut kept: Vec<Entry> = newest.into_values().collect();
    kept.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| a.path.cmp(&b.path)));
    kept.truncate(MAX_PLACES);
    kept
}

/// The line that remembers `entry`, if its path is in UTF-8.
fn line(entry: &Entry) -> Option<String> {
    let path = entry.path.to_str()?;
    let (fit, scale) = match entry.place.fit {
        Fit::Page => ("page", None),
        Fit::Width => ("width", None),
        Fit::Height => ("height", None),
        Fit::Scale(scale) => ("scale", Some(scale)),
    };
    let mut line = json!({
        "path": path,
        "page": u64::from(entry.place.page) + 1,
        "fit": fit,
        "rotation": u32::from(entry.place.turns % 4) * 90,
        "at": entry.at,
    });
    if let Some(scale) = scale {
        line["scale"] = json!(scale);
    }
    Some(line.to_string())
}

/// Writes `entries` in `directory`, which is made private if it is missing, with what is there
/// already, the newest of each path. A file there that may not be read is not replaced.
fn write(directory: &Path, entries: &[Entry]) -> io::Result<()> {
    let theirs = read_checked(directory)?;
    let directory = PrivateDir::open(directory)?;
    let all = entries.iter().cloned().chain(theirs).collect();
    let mut text = String::new();
    let most = usize::try_from(MAX_BYTES).unwrap_or(usize::MAX);
    for entry in newest_first(all) {
        let Some(line) = line(&entry) else {
            continue;
        };
        if text.len() + line.len() + 1 > most {
            break;
        }
        text.push_str(&line);
        text.push('\n');
    }
    crate::sessions::record::replace_file(&directory, FILE, PART, &text)
}

// Its tests check modes and links, which Windows has not; PDFs are macOS's anyway.
#[cfg(all(test, unix))]
mod tests;
