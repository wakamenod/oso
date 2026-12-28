//! Where reports are kept (ADR 0352, section 11): one file a session, `reports/ID.json` in oso's state directory.
//!
//! Must not depend on: the app, the channel or the UI thread; every function here touches the disk.
//!
//! - **Private and whole:** mode `0600` in a private directory, written through a part and renamed, or left as it was.
//!   A file that is a link, another user's or too large is not read, and is not replaced.
//! - **What it holds:** the worker's report, what oso saw of its files, and a TUI worker's commands. Never what a
//!   command printed, a file's contents, or the name of a file that may hold secrets.
//! - **When it goes:** as its session is archived. Past [`MAX_FILES`], the oldest that were read go first, then the
//!   oldest.
//! - It is written by any program of the user's as easily as by oso: what is read is checked as a call's is, and
//!   nothing acts on it.

use std::fs;
use std::io;
use std::path::Path;
use std::time::SystemTime;

use oso_platform::privacy::PrivateDir;
use serde_json::Value;

use super::identity::SessionId;
use super::record::{read_file, replace_file};
use super::report::Report;
use super::report::reply::Tree;
use super::worktree::seen::Files;

mod keeper;
mod text;

pub use keeper::{Asked, Hears, Keeper};

/// The directory under oso's state directory.
const DIRECTORY: &str = "reports";

/// The most reports kept.
pub const MAX_FILES: usize = 512;

/// The most bytes of one file.
pub const MAX_BYTES: usize = 2 * 1024 * 1024;

/// The most entries of the directory looked at.
const MAX_ENTRIES: usize = 4096;

/// A report, with what oso saw as it was filed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filed {
    pub report: Report,
    /// The work tree, or why nothing is known of it.
    pub tree: Result<Tree, &'static str>,
    /// What a later look at the files is compared with, if they were read.
    pub files: Option<Files>,
    /// A wake told its orchestrator of it, or will.
    pub told: bool,
    /// The person has seen it, which is not its orchestrator's reading of it.
    pub seen: bool,
}

/// What one session's file holds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Kept {
    pub filed: Option<Filed>,
    /// A TUI worker's commands, as `Record::kept` has them.
    pub commands: Option<Value>,
}

/// Writes what is kept of session `id` under `state`, in place of what was there.
///
/// # Errors
///
/// Why it is not written; what was there stays.
pub fn write(state: &Path, id: &SessionId, kept: &Kept) -> io::Result<()> {
    let directory = PrivateDir::open(state.join(DIRECTORY))?;
    let name = name(id);
    // One that may not be read is not oso's to replace.
    let new = read_file(directory.path(), &name, MAX_BYTES as u64)?.is_none();
    if new {
        make_room(&directory);
    }
    replace_file(
        &directory,
        &name,
        &format!("{name}.part"),
        &text::write(kept),
    )
}

/// What is kept of session `id` under `state`; `None` if nothing is, or what is there is none of [`write`]'s.
///
/// # Errors
///
/// If there is a file that may not be read.
pub fn read(state: &Path, id: &SessionId) -> io::Result<Option<Kept>> {
    let bytes = read_file(&state.join(DIRECTORY), &name(id), MAX_BYTES as u64)?;
    Ok(bytes.and_then(|bytes| text::read(&bytes)))
}

/// Removes what is kept of session `id` under `state`, if anything is.
///
/// # Errors
///
/// If it cannot be removed.
pub fn remove(state: &Path, id: &SessionId) -> io::Result<()> {
    let Some(directory) = PrivateDir::existing(state.join(DIRECTORY))? else {
        return Ok(());
    };
    match fs::remove_file(directory.path().join(name(id))) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

fn name(id: &SessionId) -> String {
    format!("{}.json", id.as_str())
}

/// Removes files from `directory` until one more has a place: the oldest whose report was read, else the oldest.
fn make_room(directory: &PrivateDir) {
    let Ok(entries) = fs::read_dir(directory.path()) else {
        return;
    };
    let mut files: Vec<(SystemTime, String)> = (entries.take(MAX_ENTRIES).flatten())
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            SessionId::parse(name.strip_suffix(".json")?)?;
            Some((entry.metadata().ok()?.modified().ok()?, name))
        })
        .collect();
    files.sort();
    while files.len() >= MAX_FILES {
        let was_read = |name: &str| {
            (read_file(directory.path(), name, MAX_BYTES as u64)
                .ok()
                .flatten())
            .and_then(|bytes| text::read(&bytes))
            .and_then(|kept| kept.filed)
            .is_some_and(|filed| filed.report.read)
        };
        let gone = files.iter().position(|(_, name)| was_read(name));
        let (_, name) = files.remove(gone.unwrap_or(0));
        if let Err(e) = fs::remove_file(directory.path().join(name)) {
            log::warn!("an old report could not be removed: {e}");
        }
    }
}

#[cfg(test)]
mod tests;
