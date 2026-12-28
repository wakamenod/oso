//! What a start looks at on the disk (ADR 0371), off the UI thread: the program, the open files whose
//! texts were kept, and whether there is an adapter; and the directory that an adapter runs in.
//!
//! Must not depend on: the editor's state or a process.

use std::fs;
use std::path::{Path, PathBuf};

use oso_core::buffer::DiskState;
use oso_core::editor::BuiltFile;
use oso_platform::privacy::PrivateDir;

use super::find;
use super::made::Sources;
use super::program::{self, Program};
use crate::loader::watch::state_of;

/// A look, for the start of this number.
#[derive(Debug)]
pub struct Looked {
    pub(super) start: u64,
    /// The program, or why it cannot be debugged, for a person.
    pub(super) program: Result<Program, String>,
    /// Each file whose text was kept, as it is on disk.
    pub(super) files: Vec<(BuiltFile, DiskState)>,
    /// Where the adapter is, or that there is none, for a person.
    pub(super) adapter: Result<PathBuf, String>,
}

/// Looks at the program `named` of the project at `root`, and at `files`, for the start `start`.
pub(super) fn look(start: u64, root: &Path, named: &str, files: Vec<BuiltFile>) -> Looked {
    Looked {
        start,
        program: program::look(root, named),
        files: (files.into_iter())
            .map(|file| {
                let state = state_of(fs::symlink_metadata(&file.location));
                (file, state)
            })
            .collect(),
        adapter: find::adapter(root).map(|found| found.path().to_owned()),
    }
}

/// The files of a look, as [`super::made`] compares them.
pub(super) fn sources(files: &[(BuiltFile, DiskState)]) -> Sources {
    (files.iter())
        .map(|(file, state)| {
            let stamp = match state {
                DiskState::File(stamp) => Some(*stamp),
                DiskState::Gone | DiskState::NotAFile | DiskState::Unknown => None,
            };
            (file.location.clone(), stamp)
        })
        .collect()
}

/// The empty private directory under `state`, oso's own, that an adapter runs in: made if it is not
/// there, and refused if it is a link, another's or holds anything. Nothing in it is ever deleted.
///
/// # Errors
///
/// Why it cannot be used, for a person.
pub(super) fn directory(state: &Path) -> Result<PathBuf, String> {
    let dir = PrivateDir::open(state.join("debug").join("empty"))
        .map_err(|error| format!("The debugger's directory cannot be used: {error}"))?;
    let path = dir.path().to_path_buf();
    match fs::read_dir(&path).map(|mut entries| entries.next().is_none()) {
        Ok(true) => Ok(path),
        _ => Err(format!("{} should be empty and is not", path.display())),
    }
}

#[cfg(all(test, unix))]
mod tests;
