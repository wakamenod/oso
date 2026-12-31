//! The files that have breakpoints and are not open as a program is built (ADR 0371): the host reads each
//! before the build begins, and their lines are what it found there, if the file was the same all through.
//!
//! Must not depend on: `command`, a debugger, or file I/O; the host reads and looks.
//!
//! - No text is kept. A file opened after that takes the text it loads as the one built from, if the file is
//!   still the one that was read.
//! - One that is killed keeps the rows that its breakpoints had in the text built from.

use std::path::{Path, PathBuf};

use super::{BuiltFile, Of};
use crate::breakpoint;
use crate::buffer::{Baseline, Buffer, BufferId, DiskState, FileStamp, KeptLine, Unplaced};
use crate::editor::{BuiltRow, Editor};
use crate::rope::Rope;

/// A file with breakpoints that is not open, for the host to read off the UI thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClosedFile {
    pub path: PathBuf,
    lines: Vec<KeptLine>,
}

impl ClosedFile {
    /// It was read: it is at `location`, links followed, was `file` then, and has `text`.
    pub fn read(self, location: PathBuf, file: FileStamp, text: &Rope) -> BuiltFile {
        let found = breakpoint::find(text, &self.lines);
        let rows = (self.lines.into_iter().zip(found))
            .map(|(line, at)| (line, at.there.then_some(at.row).ok_or(Unplaced::Lost)))
            .collect();
        let closed = ClosedBuilt {
            path: self.path,
            rows: Ok((file, rows)),
        };
        BuiltFile {
            location,
            of: Of::Closed(closed),
        }
    }

    /// It was not read, and `why`.
    pub fn not_read(self, why: Unplaced) -> BuiltFile {
        BuiltFile {
            location: self.path.clone(),
            of: Of::Closed(ClosedBuilt {
                path: self.path,
                rows: Err(why),
            }),
        }
    }
}

/// Where a breakpoint of a file is in the text built from.
type Row = (KeptLine, Result<usize, Unplaced>);

/// A closed file as a program was built from it, or why it is not known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ClosedBuilt {
    path: PathBuf,
    rows: Result<(FileStamp, Vec<Row>), Unplaced>,
}

impl ClosedBuilt {
    /// As the host saw the file right before the build and right after it.
    pub(super) fn seen(mut self, before: DiskState, after: DiskState) -> Self {
        if let Ok((file, _)) = &self.rows {
            let same = |seen| matches!(seen, DiskState::File(seen) if seen.same_file(*file));
            if !same(before) || !same(after) {
                self.rows = Err(Unplaced::OnDisk);
            }
        }
        self
    }
}

/// The closed files that programs were built from, each by where it is.
#[derive(Debug, Default)]
pub(in crate::editor) struct ClosedBuilts(Vec<(PathBuf, ClosedBuilt)>);

impl ClosedBuilts {
    pub(super) fn put(&mut self, location: PathBuf, closed: ClosedBuilt) {
        self.0.retain(|(at, _)| *at != location);
        self.0.push((location, closed));
    }

    pub(super) fn forget(&mut self, root: &Path) {
        (self.0).retain(|(at, closed)| !at.starts_with(root) && !closed.path.starts_with(root));
    }

    /// Keeps the rows that `buffer`'s breakpoints have in the text built from, if that is known, as it goes.
    pub(in crate::editor) fn keep(&mut self, buffer: &Buffer) {
        let rows = buffer.breakpoints();
        let known = buffer.known_built_file().filter(|_| !rows.is_empty());
        let (Some(file), Some(path), Some(baseline)) = (known, buffer.path(), buffer.baseline())
        else {
            return;
        };
        let rows = (buffer.kept_breakpoints().into_iter())
            .zip(buffer.lines_as_built(rows))
            .collect();
        let closed = ClosedBuilt {
            path: path.to_path_buf(),
            rows: Ok((file, rows)),
        };
        self.put(baseline.location.clone(), closed);
    }
}

impl Editor {
    /// The files of `root` that have breakpoints and are not open, for the host to read before a build.
    pub fn closed_files_to_build(&self, root: &Path) -> Vec<ClosedFile> {
        (self.closed_breakpoints.under(root))
            .filter(|(path, _)| !self.is_open_at(path))
            .map(|(path, lines)| ClosedFile {
                path: path.to_path_buf(),
                lines: lines.to_vec(),
            })
            .collect()
    }

    /// The breakpoints of the files of `root` that are not open, as [`Self::breakpoints_as_built`] has them.
    pub(in crate::editor) fn closed_as_built(
        &self,
        root: &Path,
    ) -> impl Iterator<Item = (PathBuf, Vec<BuiltRow>)> {
        let builts = &self.closed_breakpoints.builts.0;
        (self.closed_breakpoints.under(root)).filter_map(move |(path, lines)| {
            let built = builts.iter().find(|(_, closed)| closed.path == path);
            let location = built.map_or(path, |(at, _)| at);
            if self.is_open_at(location) {
                return None;
            }
            let row = |line: &KeptLine| match built.map(|(_, closed)| &closed.rows) {
                Some(Ok((_, rows))) => (rows.iter())
                    .find(|(of, _)| (of.row, of.mark) == (line.row, line.mark))
                    .map_or(Err(Unplaced::Changed), |(_, row)| *row),
                Some(Err(why)) => Err(*why),
                None => Err(Unplaced::NoText),
            };
            let rows = (lines.iter())
                .map(|line| BuiltRow {
                    row: line.row,
                    built: row(line),
                    condition: line.condition.clone(),
                })
                .collect();
            Some((location.to_path_buf(), rows))
        })
    }

    fn is_open_at(&self, location: &Path) -> bool {
        let at = |of: &Baseline| of.location == location;
        (self.buffers()).any(|(_, buffer)| {
            buffer.loading().is_none()
                && (buffer.path() == Some(location) || buffer.baseline().is_some_and(at))
        })
    }

    /// The buffer `id` has loaded: its text is the one a program was built from if its file is the one that
    /// was read for that build.
    pub(in crate::editor) fn take_closed_built(&mut self, id: BufferId) {
        let Some(location) = (self.buffer(id))
            .filter(|buffer| buffer.loading().is_none())
            .and_then(|buffer| Some(buffer.baseline()?.location.clone()))
        else {
            return;
        };
        let builts = &mut self.closed_breakpoints.builts.0;
        let Some(at) = builts.iter().position(|(at, _)| *at == location) else {
            return;
        };
        let (_, closed) = builts.remove(at);
        let room = self.built_room();
        if let Some(buffer) = self.buffer_mut(id) {
            match closed.rows {
                Ok((file, _)) => buffer.take_built(file, room),
                Err(why) => buffer.forget_built(why),
            }
        }
    }
}

#[cfg(test)]
mod tests;
