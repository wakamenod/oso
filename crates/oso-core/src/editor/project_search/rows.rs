//! What a project's search asks of the host and gets back (ADR 0114): the request, a row of a line
//! found, and the row `RET` took.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads or I/O.
//!
//! No `Debug` here says what is searched for or what was found.

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use crate::project::LineQuery;

/// A search of a project's files the host should start, as `M-s r` asks (ADR 0114). `Debug`
/// gives its generation only.
#[derive(Clone)]
pub struct ProjectSearchRequest {
    /// The search it is, which [`Editor::rows_found`] is given back.
    pub generation: u64,
    /// The project's root, which the walk starts from and the rows' paths are relative to.
    pub root: PathBuf,
    /// What a line must match.
    pub query: Arc<LineQuery>,
    /// The live search's generation: the host stops at its next file or block once this has
    /// moved past [`ProjectSearchRequest::generation`].
    pub live: Arc<AtomicU64>,
    /// The search whose lines hold every one this one can find, as its input narrows that one's
    /// and it ended without a limit: the host looks only through them, if it still has them.
    pub narrow: Option<u64>,
}

impl fmt::Debug for ProjectSearchRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProjectSearchRequest")
            .field("generation", &self.generation)
            .finish_non_exhaustive()
    }
}

/// A line a search found: its file's path from the root, its number from 1, the offset of its
/// start in the file in bytes, which the preview reads from, the column of its first match in
/// characters, and what of it a row shows, empty for a file that may hold secrets, whose text
/// is never shown. `Debug` says nothing of it.
#[derive(Clone)]
pub struct ProjectSearchRow {
    pub path: Box<str>,
    pub line: usize,
    pub offset: u64,
    pub column: usize,
    pub text: Box<str>,
    pub secret: bool,
}

impl fmt::Debug for ProjectSearchRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProjectSearchRow").finish_non_exhaustive()
    }
}

/// The row `RET` took: the file, the line from 1 and the column in characters, from 0.
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectSearchHit {
    pub path: PathBuf,
    pub line: usize,
    pub column: usize,
}

impl fmt::Debug for ProjectSearchHit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProjectSearchHit")
            .field("line", &self.line)
            .field("column", &self.column)
            .finish_non_exhaustive()
    }
}
