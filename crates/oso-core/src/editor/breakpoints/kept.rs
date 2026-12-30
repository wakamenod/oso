//! The breakpoints that the host keeps on disk while oso is not there (ADR 0371): what changed since it last
//! asked, and what it read as oso started.
//!
//! Must not depend on: file I/O or the host; it writes and reads the file.
//!
//! - Only of a file that may stand among the recent ones (ADR 0148), so none that may hold secrets.
//! - An edit in a file with breakpoints counts as a change, as it can change the line of one and so its mark.
//!   The marks are made by [`ChangedBreakpoints::lines`], for the host to call off the UI thread.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::{Closed, MAX_CLOSED};
use crate::breakpoint::Breakpoints;
use crate::buffer::{Buffer, KeptLine};
use crate::editor::Editor;
use crate::editor::recent_files::recordable;
use crate::rope::Rope;

/// A file's breakpoints, changed since the host last asked, with the text they are in, sharing its memory.
pub struct ChangedBreakpoints {
    path: PathBuf,
    points: Points,
}

/// Those of an open file and its text, or of a closed one.
enum Points {
    Open(Breakpoints, Rope),
    Closed(Vec<KeptLine>),
}

impl ChangedBreakpoints {
    /// The file's path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Each breakpoint as it is kept, none if all were taken away.
    pub fn lines(&self) -> Vec<KeptLine> {
        match &self.points {
            Points::Open(points, text) => points.kept(text),
            Points::Closed(lines) => lines.clone(),
        }
    }

    /// Those of `buffer`, if they changed since they were last asked for and may be kept.
    pub(super) fn of(buffer: &mut Buffer) -> Option<Self> {
        if buffer.loading().is_some() || buffer.agent_pending() || !buffer.take_breaks_changed() {
            return None;
        }
        Some(Self {
            path: recordable(buffer)?.to_path_buf(),
            points: Points::Open(buffer.breaks_points().clone(), buffer.text().clone()),
        })
    }

    /// The `lines` left of the closed file at `path`.
    pub(super) fn closed(path: PathBuf, lines: Vec<KeptLine>) -> Self {
        let points = Points::Closed(lines);
        Self { path, points }
    }
}

impl Editor {
    /// The breakpoints of each file, open or closed since, that changed since this was last asked. A pass
    /// over the buffers, and nothing more if none did. An open file's that the person was not asked for yet, or
    /// that loads, wait.
    pub fn take_changed_breakpoints(&mut self) -> Vec<ChangedBreakpoints> {
        let mut changed = std::mem::take(&mut self.closed_breakpoints.changed);
        let open = self.buffers.iter_mut();
        changed.extend(open.filter_map(|(_, buffer)| ChangedBreakpoints::of(buffer)));
        changed
    }

    /// Takes in the breakpoints that the host read as oso started, those changed last first: a file's go to its
    /// buffer if it is loaded, else they wait for it with the closed files'. A file that has some here
    /// keeps those.
    pub fn remember_breakpoints(&mut self, read: Vec<(PathBuf, Vec<KeptLine>)>) {
        let closed = &self.closed_breakpoints.files;
        let known: HashSet<&Path> = (self.buffers.iter())
            .filter(|(_, buffer)| !buffer.breakpoints().is_empty())
            .filter_map(|(_, buffer)| buffer.path())
            .chain(closed.iter().map(|closed| &*closed.path))
            .collect();
        let mut read: Vec<Closed> = (read.into_iter())
            .filter(|(path, lines)| !lines.is_empty() && !known.contains(&**path))
            .take(MAX_CLOSED - closed.len().min(MAX_CLOSED))
            .map(|(path, lines)| Closed {
                place: path.clone(),
                path,
                lines,
                may_be_kept: true,
            })
            .collect();
        read.reverse();
        // Closed before any that this oso closed.
        self.closed_breakpoints.files.splice(0..0, read);
        let open: Vec<_> = self.buffers().map(|(id, _)| id).collect();
        for id in open {
            self.breakpoints_come_back(id);
        }
    }
}

#[cfg(test)]
mod tests;
