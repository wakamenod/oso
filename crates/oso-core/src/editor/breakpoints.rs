//! Breakpoints as the person sets them (ADR 0371): on the lines of a window's cursors, kept for a
//! file whose buffer was killed, and listed for a project.
//!
//! Must not depend on: `command`, a debugger, or file I/O.
//!
//! - An open file's follow its buffer's edits (`buffer/breaks.rs`). A closed file's are its line
//!   numbers and marks, and go back to its buffer once it is loaded again.
//! - The host keeps them over a quit (`kept`).

use std::path::{Path, PathBuf};

pub use kept::ChangedBreakpoints;

use super::Editor;
use super::built::ClosedBuilts;
use super::recent_files::recordable;
use super::results::{ListedMessage, ListedPlaces, PlacesKind};
use super::runs::in_root;
use super::servers::{ListedHit, VisitColumn};
use crate::buffer::{Buffer, BufferId, Condition, KeptLine};
use crate::diagnostic::Severity;

/// The most closed files whose breakpoints are kept. Past that, those of the file closed first go.
const MAX_CLOSED: usize = 200;

const LOADS: &str = "Wait until the file is loaded";
const FULL: &str = "The file has 1,000 breakpoints, the most it may have";

/// The breakpoints of closed files.
#[derive(Default)]
pub(super) struct ClosedBreakpoints {
    /// The one closed last at the end.
    files: Vec<Closed>,
    /// Those that changed before their buffer went, and the host did not ask for yet.
    changed: Vec<ChangedBreakpoints>,
    /// The files among them that programs were built from.
    pub(super) builts: ClosedBuilts,
    /// Whether the host keeps none over a quit, as a newer oso wrote its file.
    not_kept: bool,
}

/// A closed file's.
struct Closed {
    path: PathBuf,
    /// Where its path led, links followed.
    place: PathBuf,
    lines: Vec<KeptLine>,
    /// Whether the host may keep them: not of a file that may hold secrets, whatever its path is.
    may_be_kept: bool,
}

impl ClosedBreakpoints {
    /// Keeps those of `buffer`, which goes.
    pub(super) fn keep(&mut self, buffer: &mut Buffer) {
        self.builts.keep(buffer);
        self.changed.extend(ChangedBreakpoints::of(buffer));
        let Some(path) = buffer.path().filter(|_| !buffer.breakpoints().is_empty()) else {
            return;
        };
        let place = (buffer.baseline()).map_or(path, |baseline| &baseline.location);
        self.files.retain(|closed| closed.path != path);
        if self.files.len() == MAX_CLOSED {
            self.files.remove(0);
        }
        self.files.push(Closed {
            path: path.to_path_buf(),
            place: place.to_path_buf(),
            lines: buffer.kept_breakpoints(),
            may_be_kept: recordable(buffer).is_some(),
        });
    }

    /// Takes away the one on `row` of the file at `path`; `None` if there is none.
    fn delete(&mut self, path: &Path, row: usize) -> Option<()> {
        let at = self.files.iter().position(|closed| closed.path == path)?;
        let lines = &mut self.files[at].lines;
        lines.remove(lines.iter().position(|line| line.row == row)?);
        let lines = lines.clone();
        if self.files[at].may_be_kept {
            let changed = ChangedBreakpoints::closed(path.to_path_buf(), lines);
            self.changed.push(changed);
        }
        if self.files[at].lines.is_empty() {
            self.files.remove(at);
        }
        Some(())
    }

    /// Those of each file under `root`, by its path or where that led.
    pub(super) fn under(&self, root: &Path) -> impl Iterator<Item = (&Path, &[KeptLine])> {
        (self.files.iter())
            .filter(move |closed| closed.path.starts_with(root) || closed.place.starts_with(root))
            .map(|closed| (&*closed.path, &*closed.lines))
    }

    /// Those of the file at `path`, which are its buffer's from now on.
    fn take(&mut self, path: &Path) -> Option<Vec<KeptLine>> {
        let at = self.files.iter().position(|closed| closed.path == path)?;
        Some(self.files.remove(at).lines)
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
        let (id, rows) = self.rows_for_breakpoints()?;
        let buffer = self.buffer_mut(id).ok_or("The buffer is gone")?;
        let set = buffer.breakpoints();
        let missing: Vec<usize> = (rows.iter().copied())
            .filter(|row| set.binary_search(row).is_err())
            .collect();
        let rows = if missing.is_empty() { rows } else { missing };
        let mut full = false;
        for row in rows {
            full |= buffer.toggle_breakpoint(row).is_none();
        }
        self.note_breakpoints_changed();
        if full { Err(FULL) } else { Ok(()) }
    }

    /// The buffer of the selected window, and its rows that a cursor is on, in order.
    ///
    /// # Errors
    ///
    /// Why the buffer takes no breakpoint, to say.
    fn rows_for_breakpoints(&self) -> Result<(BufferId, Vec<usize>), &'static str> {
        let (window, buffer) = self.current();
        if buffer.path().is_none() || buffer.is_internal() {
            return Err("Breakpoints are set in files");
        }
        if buffer.loading().is_some() {
            return Err(LOADS);
        }
        let text = buffer.text();
        let mut rows: Vec<usize> = (window.selections.iter())
            .map(|selection| text.offset_to_point(selection.cursor).row)
            .collect();
        rows.sort_unstable();
        rows.dedup();
        Ok((window.buffer(), rows))
    }

    /// Has a program stop on each line of the selected window that a cursor is on only if `text` holds there: a
    /// line with no breakpoint gets one. With a blank `text` the breakpoints there have no condition any more.
    ///
    /// # Errors
    ///
    /// Why nothing, or not all of it, was done, to say.
    pub fn set_breakpoint_conditions(&mut self, text: &str) -> Result<(), &'static str> {
        const BAD: &str = "A condition is one line of at most 1,024 bytes";
        let condition = if text.trim().is_empty() {
            None
        } else {
            Some(Condition::new(text).ok_or(BAD)?)
        };
        let (id, rows) = self.rows_for_breakpoints()?;
        let buffer = self.buffer_mut(id).ok_or("The buffer is gone")?;
        let has = |buffer: &Buffer, row| buffer.breakpoints().binary_search(row).is_ok();
        if condition.is_none() && !rows.iter().any(|row| has(buffer, row)) {
            return Err("No breakpoint here, and no condition was typed");
        }
        let mut full = false;
        for row in &rows {
            if condition.is_some() && !has(buffer, row) {
                full |= buffer.toggle_breakpoint(*row).is_none();
            }
            buffer.set_breakpoint_condition(*row, condition.clone());
        }
        self.note_breakpoints_changed();
        if full { Err(FULL) } else { Ok(()) }
    }

    /// The condition of the breakpoint on the line of the tiled selected window's cursor, if it has one and the
    /// buffer holds no secrets.
    pub fn breakpoint_condition_at_point(&self) -> Option<&Condition> {
        let (window, buffer) = self.tiled();
        let cursor = window.selections.primary().cursor;
        let row = buffer.text().offset_to_point(cursor).row;
        buffer
            .breakpoint_condition(row)
            .filter(|_| !buffer.is_secret())
    }

    /// Gives the buffer `id`, whose file has loaded, the breakpoints it had when it was last closed.
    pub(super) fn breakpoints_come_back(&mut self, id: BufferId) {
        let path = (self.buffer(id))
            .filter(|buffer| buffer.loading().is_none() && buffer.breakpoints().is_empty())
            .and_then(|buffer| buffer.path().map(Path::to_path_buf));
        let Some(lines) = path.and_then(|path| self.closed_breakpoints.take(&path)) else {
            return;
        };
        if let Some(buffer) = self.buffer_mut(id) {
            buffer.find_breakpoints(&lines);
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

    /// Takes away the breakpoint on the line at the cursor of the list of breakpoints, and makes the list
    /// again.
    ///
    /// # Errors
    ///
    /// Why none is taken away, to say.
    pub fn delete_listed_breakpoint(&mut self) -> Result<(), &'static str> {
        const MOVED: &str = "The breakpoint is not there now: g makes the list again";
        let (path, line) = self.listed_breakpoint()?;
        let row = line.checked_sub(1).ok_or(MOVED)?;
        let has = |buffer: &Buffer| buffer.breakpoints().binary_search(&row).is_ok();
        let open = (self.buffers.iter_mut())
            .find(|(_, buffer)| buffer.path() == Some(&*path) && has(buffer));
        if let Some((_, buffer)) = open {
            if buffer.loading().is_some() {
                return Err(LOADS);
            }
            buffer.toggle_breakpoint(row);
        } else {
            self.closed_breakpoints.delete(&path, row).ok_or(MOVED)?;
        }
        self.note_breakpoints_changed();
        self.search_results_again()
    }

    /// Says whether the host keeps none over a quit, as a newer oso wrote its file.
    pub fn set_breakpoints_not_kept(&mut self, not_kept: bool) {
        self.closed_breakpoints.not_kept = not_kept;
    }

    /// Whether breakpoints go when oso ends, as a newer oso wrote the host's file.
    pub fn breakpoints_are_not_kept(&self) -> bool {
        self.closed_breakpoints.not_kept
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
                let said = buffer.breakpoint_condition(*row).and_then(said);
                (path.to_path_buf(), ListedHit::Buffer { id, offset }, said)
            })
        });
        let closed = &self.closed_breakpoints.files;
        let mut closed: Vec<_> = (closed.iter())
            .filter(|closed| closed.path.starts_with(root) || closed.place.starts_with(root))
            .collect();
        closed.sort_unstable_by_key(|closed| &closed.path);
        let closed = closed.into_iter().flat_map(|closed| {
            closed.lines.iter().map(|line| {
                let said = line.condition.as_ref().and_then(said);
                let (path, line) = (closed.path.clone(), line.row + 1);
                let column = VisitColumn::Utf8(0);
                (path.clone(), ListedHit::File { path, line, column }, said)
            })
        });
        let kind = PlacesKind::Breakpoints(self.debug_stops());
        self.places_of(root, kind, open.chain(closed), false)
    }
}

/// What the list says of a breakpoint with `condition`.
fn said(condition: &Condition) -> Option<ListedMessage> {
    ListedMessage::new(Severity::Information, &format!("if {}", condition.as_str()))
}

mod kept;
#[cfg(test)]
mod tests;
