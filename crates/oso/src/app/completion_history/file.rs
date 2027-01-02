//! The items the person chose from the completion popup, kept in `completion/completion-history`
//! in the per-user state directory (ADR 0295): the first line its version and its last clear,
//! then one JSON object a line, a choice's mode, its label and when it was made, the newest
//! first. Labels only: nothing else of an item, no file and no position.
//!
//! Must not depend on: the UI or the popup. How the file is read, merged and replaced is
//! `stamped`'s; this has its names, its bound and its tests.

use crate::app::agent::sites::COMPLETION_HISTORY;

/// The directory under the state directory, as the agent channel's list of files it never
/// opens names it.
pub(super) const DIRECTORY: &str = COMPLETION_HISTORY.directory;
/// Held while a write reads, merges and replaces the file; it holds nothing.
pub(super) const LOCK: &str = "completion-history.lock";
/// The most bytes read or written of the file: 64 modes of 100 choices of 128-byte labels fit.
pub(super) const MAX_BYTES: u64 = 1024 * 1024;

#[cfg(all(test, unix))]
use super::history::Entry;
#[cfg(test)]
use super::history::History;
#[cfg(test)]
use crate::app::stamped::{parse, text};
#[cfg(all(test, unix))]
use {crate::app::stamped::write, std::io, std::path::Path};

#[cfg(all(test, unix))]
const FILE: &str = COMPLETION_HISTORY.file;
#[cfg(all(test, unix))]
const PART: &str = COMPLETION_HISTORY.part;

/// [`crate::app::stamped::read`] for this history.
#[cfg(all(test, unix))]
fn read(directory: &Path) -> io::Result<History> {
    crate::app::stamped::read(directory)
}

#[cfg(test)]
mod bytes_tests;
// The private directory these tests use is a Unix one.
#[cfg(all(test, unix))]
mod tests;
