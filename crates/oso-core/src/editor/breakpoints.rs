//! Breakpoints as the person sets them (ADR 0371): on the lines of a window's cursors, kept for a
//! file whose buffer was killed, and listed for a project.
//!
//! Must not depend on: `command`, a debugger, or file I/O.
//!
//! - An open file's follow its buffer's edits (`buffer/breaks.rs`). A closed file's are its line
//!   numbers, and go back to its buffer once it is loaded again.
//! - They are in memory alone.

use std::path::{Path, PathBuf};

use super::Editor;
use super::results::{ListedPlaces, PlacesKind};
use super::runs::in_root;
use super::servers::{ListedHit, VisitColumn};
use crate::buffer::{Buffer, BufferId};

/// The most closed files whose breakpoints are kept. Past that, those of the file closed first go.
const MAX_CLOSED: usize = 200;

/// The breakpoints of closed files, the one closed last at the end.
#[derive(Default)]
pub(super) struct ClosedBreakpoints(Vec<Closed>);

/// A closed file's.
struct Closed {
    path: PathBuf,
    /// Where its path led, links followed.
    place: PathBuf,
    rows: Vec<usize>,
}

impl ClosedBreakpoints {
    /// Keeps those of `buffer`, which goes.
    pub(super) fn keep(&mut self, buffer: &Buffer) {
        let rows = buffer.breakpoints();
        let Some(path) = buffer.path().filter(|_| !rows.is_empty()) else {
            return;
        };
        let place = (buffer.baseline()).map_or(path, |baseline| &baseline.location);
        self.0.retain(|closed| closed.path != path);
        if self.0.len() == MAX_CLOSED {
            self.0.remove(0);
        }
        self.0.push(Closed {
            path: path.to_path_buf(),
            place: place.to_path_buf(),
            rows: rows.to_vec(),
        });
    }

    /// Those of the file at `path`, which are its buffer's from now on.
    fn take(&mut self, path: &Path) -> Option<Vec<usize>> {
        let at = self.0.iter().position(|closed| closed.path == path)?;
        Some(self.0.remove(at).rows)
    }
}

impl Editor {
    /// Sets a breakpoint on each line of the selected window that a cursor is on, or takes them all
    /// away if each has one.
    ///
    /// # Errors
    ///
    /// Why the buffer takes none, to say.
    pub fn toggle_breakpoints(&mut self) -> Result<(), &'static str> {
        let (window, buffer) = self.current();
        if buffer.path().is_none() || buffer.is_internal() {
            return Err("Breakpoints are set in files");
        }
        if buffer.loading().is_some() {
            return Err("Wait until the file is loaded");
        }
        let text = buffer.text();
        let mut rows: Vec<usize> = (window.selections.iter())
            .map(|selection| text.offset_to_point(selection.cursor).row)
            .collect();
        rows.sort_unstable();
        rows.dedup();
        let set = buffer.breakpoints();
        let missing: Vec<usize> = (rows.iter().copied())
            .filter(|row| set.binary_search(row).is_err())
            .collect();
        let rows = if missing.is_empty() { rows } else { missing };
        let id = window.buffer();
        let buffer = self.buffer_mut(id).ok_or("The buffer is gone")?;
        let mut full = false;
        for row in rows {
            full |= buffer.toggle_breakpoint(row).is_none();
        }
        self.note_breakpoints_changed();
        if full {
            return Err("The file has 1,000 breakpoints, the most it may have");
        }
        Ok(())
    }

    /// Gives the buffer `id`, whose file has loaded, the breakpoints it had when it was last closed.
    pub(super) fn breakpoints_come_back(&mut self, id: BufferId) {
        let path = (self.buffer(id))
            .filter(|buffer| buffer.loading().is_none() && buffer.breakpoints().is_empty())
            .and_then(|buffer| buffer.path().map(Path::to_path_buf));
        let Some(rows) = path.and_then(|path| self.closed_breakpoints.take(&path)) else {
            return;
        };
        if let Some(buffer) = self.buffer_mut(id) {
            buffer.set_breakpoints(rows);
        }
    }

    /// Lists the breakpoints of the project of the selected window's buffer, or of its directory if
    /// it is in none, in a buffer (ADR 0368).
    ///
    /// # Errors
    ///
    /// Why nothing is listed, to say.
    pub fn list_breakpoints(&mut self) -> Result<(), &'static str> {
        let root = self.run_root(self.window().buffer());
        let places = self.breakpoint_places(&root);
        if places.files.is_empty() && places.left_out == 0 {
            return Err("No breakpoints here");
        }
        self.list_places(root, places)
    }

    /// Whether a file under `root`, open or closed, has a breakpoint.
    pub fn has_breakpoint(&self, root: &Path) -> bool {
        let places = self.breakpoint_places(root);
        !places.files.is_empty() || places.left_out > 0
    }

    /// The places of the breakpoints under `root`: open files first, then closed ones, each by path.
    pub(super) fn breakpoint_places(&self, root: &Path) -> ListedPlaces {
        let mut open: Vec<(&Path, BufferId, &Buffer)> = (self.buffers())
            .filter(|(_, buffer)| !buffer.breakpoints().is_empty())
            .filter_map(|(id, buffer)| Some((buffer.path()?, id, buffer)))
            .filter(|(_, _, buffer)| in_root(buffer, root))
            .collect();
        open.sort_unstable_by_key(|(path, ..)| *path);
        let open = open.into_iter().flat_map(|(path, id, buffer)| {
            (buffer.breakpoints().iter()).map(move |row| {
                let offset = buffer.text().line_start(*row);
                (path.to_path_buf(), ListedHit::Buffer { id, offset }, None)
            })
        });
        let closed = &self.closed_breakpoints.0;
        let mut closed: Vec<_> = (closed.iter())
            .filter(|closed| closed.path.starts_with(root) || closed.place.starts_with(root))
            .collect();
        closed.sort_unstable_by_key(|closed| &closed.path);
        let closed = closed.into_iter().flat_map(|closed| {
            closed.rows.iter().map(|row| {
                let (path, line) = (closed.path.clone(), row + 1);
                let column = VisitColumn::Utf8(0);
                (path.clone(), ListedHit::File { path, line, column }, None)
            })
        });
        self.places_of(root, PlacesKind::Breakpoints, open.chain(closed), false)
    }
}

#[cfg(test)]
mod tests;
