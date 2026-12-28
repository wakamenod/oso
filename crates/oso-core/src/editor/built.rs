//! The texts a program was built from (ADR 0371): kept of the open files of its root as its build
//! begins, within a bound for all of them together, and used once the host has looked at the files.
//!
//! Must not depend on: `command`, a debugger, or file I/O; the host says when and looks.

use std::path::{Path, PathBuf};

use super::Editor;
use super::runs::in_root;
use crate::buffer::{BufferId, BuiltStamp, DiskState, Unplaced};

/// The most bytes of all the texts kept, of every root together.
const MAX_ALL: usize = 64 << 20;
/// The most files whose text is kept, of every root together.
const MAX_FILES: usize = 1024;

/// An open file whose text was kept for a build, which the host looks at off the UI thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuiltFile {
    buffer: BufferId,
    /// Where the file is, links followed.
    pub location: PathBuf,
    stamp: BuiltStamp,
}

impl Editor {
    /// Keeps the text of each open file of `root` as the one a program is built from, in place of
    /// what was kept there, in the order they were opened: at most 1,024 files and 64 MiB with
    /// those of other roots. None is used before [`Self::built_files_seen`] was told of the files
    /// returned. [`Buffer::lines_as_built`](crate::buffer::Buffer::lines_as_built) says why of a
    /// file left out.
    pub fn keep_built_texts(&mut self, root: &Path) -> Vec<BuiltFile> {
        self.forget_built_texts(root);
        let (mut files, mut bytes) = (self.buffers.iter())
            .filter_map(|(_, buffer)| buffer.built_len())
            .fold((0, 0), |(files, bytes), len| (files + 1, bytes + len));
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
                buffer: *id,
                location: baseline.location.clone(),
                stamp,
            });
        }
        kept
    }

    /// Takes in what the host saw of each file right before the build began, once its text was
    /// kept, and right after it ended. A text whose file was not the same both times is let go, as
    /// the build may have read another. What is said for an older build is dropped.
    pub fn built_files_seen(&mut self, seen: &[(BuiltFile, DiskState, DiskState)]) {
        for (file, before, after) in seen {
            if let Some(buffer) = self.buffer_mut(file.buffer) {
                buffer.built_file_seen(file.stamp, *before, *after);
            }
        }
    }

    /// Lets go of the texts kept of the files of `root`.
    pub fn forget_built_texts(&mut self, root: &Path) {
        for (_, buffer) in &mut self.buffers {
            if in_root(buffer, root) {
                buffer.forget_built(Unplaced::NoText);
            }
        }
    }
}

#[cfg(test)]
mod tests;
