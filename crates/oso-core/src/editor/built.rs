//! The texts a program was built from (ADR 0371): kept of the open files of its root as its build
//! begins, within a bound for all of them together, and used once the host has looked at the files. Of those
//! not open that have breakpoints, the host reads the lines (`closed`).
//!
//! Must not depend on: `command`, a debugger, or file I/O; the host says when and looks.

use std::path::{Path, PathBuf};

pub(super) use closed::ClosedBuilts;
pub use closed::ClosedFile;

use super::Editor;
use super::runs::in_root;
use crate::buffer::{Buffer, BufferId, BuiltStamp, DiskState, Unplaced};

/// The most bytes of all the texts kept, of every root together.
const MAX_ALL: usize = 64 << 20;
/// The most files whose text is kept, of every root together.
const MAX_FILES: usize = 1024;

mod closed;

/// A file that a program is built from, which the host looks at off the UI thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuiltFile {
    /// Where the file is, links followed.
    pub location: PathBuf,
    of: Of,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Of {
    /// The buffer that keeps its text.
    Open(BufferId, BuiltStamp),
    /// What was read of it.
    Closed(closed::ClosedBuilt),
}

impl BuiltFile {
    /// Whether it was not open, and so has breakpoints.
    pub fn is_closed(&self) -> bool {
        matches!(self.of, Of::Closed(_))
    }
}

impl Editor {
    /// Keeps the text of each open file of `root` as the one a program is built from, in place of
    /// what was kept there, in the order they were opened: at most 1,024 files and 64 MiB with
    /// those of other roots. None is used before [`Self::built_files_seen`] was told of the files
    /// returned. [`Buffer::lines_as_built`](crate::buffer::Buffer::lines_as_built) says why of a
    /// file left out.
    pub fn keep_built_texts(&mut self, root: &Path) -> Vec<BuiltFile> {
        self.forget_built_texts(root);
        let (mut files, mut bytes) = self.built_kept();
        let mut kept = Vec::new();
        for (id, buffer) in &mut self.buffers {
            if !in_root(buffer, root) {
                continue;
            }
            let room = MAX_ALL.saturating_sub(bytes);
            let Some(stamp) = buffer.keep_built(room) else {
                continue;
            };
            let Some(baseline) = buffer.baseline().filter(|_| files < MAX_FILES) else {
                buffer.forget_built(Unplaced::NoRoom);
                continue;
            };
            files += 1;
            bytes += buffer.built_len().unwrap_or(0);
            kept.push(BuiltFile {
                location: baseline.location.clone(),
                of: Of::Open(*id, stamp),
            });
        }
        kept
    }

    /// How many texts are kept, and their bytes.
    fn built_kept(&self) -> (usize, usize) {
        (self.buffers.iter())
            .filter_map(|(_, buffer)| buffer.built_len())
            .fold((0, 0), |(files, bytes), len| (files + 1, bytes + len))
    }

    /// The bytes that one more text may have.
    fn built_room(&self) -> usize {
        let (files, bytes) = self.built_kept();
        if files < MAX_FILES {
            MAX_ALL.saturating_sub(bytes)
        } else {
            0
        }
    }

    /// Takes in what the host saw of each file right before the build began, once its text was
    /// kept, and right after it ended. A text whose file was not the same both times is let go, as
    /// the build may have read another. What is said for an older build is dropped.
    pub fn built_files_seen(&mut self, seen: &[(BuiltFile, DiskState, DiskState)]) {
        for (file, before, after) in seen {
            match &file.of {
                Of::Open(id, stamp) => {
                    if let Some(buffer) = self.buffer_mut(*id) {
                        buffer.built_file_seen(*stamp, *before, *after);
                    }
                }
                Of::Closed(closed) => {
                    let closed = closed.clone().seen(*before, *after);
                    self.closed_breakpoints
                        .builts
                        .put(file.location.clone(), closed);
                    // Opened while the build ran.
                    let at = |of: &Buffer| {
                        of.baseline()
                            .is_some_and(|baseline| baseline.location == file.location)
                    };
                    let open = self.buffers().find(|(_, buffer)| at(buffer));
                    if let Some(id) = open.map(|(id, _)| id) {
                        self.take_closed_built(id);
                    }
                }
            }
        }
    }

    /// Lets go of the texts kept of the files of `root`.
    pub fn forget_built_texts(&mut self, root: &Path) {
        self.closed_breakpoints.builts.forget(root);
        for (_, buffer) in &mut self.buffers {
            if in_root(buffer, root) {
                buffer.forget_built(Unplaced::NoText);
            }
        }
    }
}

#[cfg(test)]
mod tests;
