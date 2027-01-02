//! Visiting files: the visits commands ask the host for, the file a load stopped as too large,
//! which the next visit of it asks about (ADR 0087), and a visit at a place (ADR 0114): once the
//! file's buffer shows with that line, the selected window goes to it, with the place before on
//! the mark ring. Also finding the open buffer that visits a file, by its path or its device and
//! inode, for a visit and a preview.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads or I/O; the host loads the
//! file and says when text came.

use std::path::{Path, PathBuf};

use super::Editor;
use crate::buffer::{Acted, Buffer, BufferId};
use crate::rope::Rope;
use crate::sum_tree::Bias;
use crate::window::WindowId;

/// A column on a line, as what gave it counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VisitColumn {
    /// In characters, as a person counts them.
    Chars(usize),
    /// In UTF-8 bytes.
    Utf8(usize),
    /// In UTF-16 code units, the protocol's default.
    Utf16(usize),
}

/// A visit a command asked the host for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AskedVisit {
    pub path: PathBuf,
    /// The most bytes the load may read.
    pub limit: u64,
    /// Who asked: the person's visit goes in the recent files once loaded (ADR 0148).
    pub by: Acted,
    /// It was chosen from the recent files: a load that finds nothing there drops it from them
    /// and opens nothing, rather than a new file (ADR 0148).
    pub from_recent: bool,
}

/// A visit of the first of several places a file may be, which the host looks for on a thread
/// of its own before it visits one, at a line (ADR 0334): a diff's file, under the diff's
/// directory and its project's root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FirstVisit {
    /// The places, in order.
    pub candidates: Vec<PathBuf>,
    /// From 1.
    pub line: usize,
    /// In characters, from 0.
    pub column: usize,
    /// What the echo area says when none is there.
    pub missing: String,
    /// The window it was asked in: the file opens only while that window is still selected.
    pub window: WindowId,
}

/// The visits commands asked the host for, and the file a load stopped as too large.
#[derive(Debug, Default)]
pub(super) struct Visits {
    /// Files commands asked to visit.
    asked: Vec<AskedVisit>,
    /// Visits of the first place of several that holds a file (ADR 0334).
    firsts: Vec<FirstVisit>,
    /// A file a load stopped as too large, with its size, which `C-x C-f` asks about (ADR 0087).
    large: Option<(PathBuf, u64)>,
    /// The files one command line named, in its order, that no window has shown with their text
    /// yet: each with its line, from 1, and column, in characters from 0, if it has them
    /// (ADR 0394).
    places: Vec<(BufferId, Option<(usize, usize)>)>,
}

/// A file to go to a place in once a visit shows it, with the line and column, and whether the
/// window showed another file as it was asked for, so that it lands as in a buffer newly shown
/// (ADR 0317); and the window selected then, where it lands even if another is selected by the
/// time the file has loaded.
pub(super) type VisitPlace = (PathBuf, usize, VisitColumn, bool, WindowId);

impl Editor {
    /// Asks the host to visit `path` in the selected window, reading at most `limit` bytes, as a
    /// command cannot start a load itself. A buffer that visits that path already is shown at
    /// once instead, unless the agent channel is still opening it.
    pub fn request_visit(&mut self, path: PathBuf, limit: u64) {
        self.ask_visit(path, limit, false);
    }

    /// [`Editor::request_visit`] of a file chosen from the recent files (ADR 0148).
    pub fn request_recent_visit(&mut self, path: PathBuf, limit: u64) {
        self.ask_visit(path, limit, true);
    }

    fn ask_visit(&mut self, path: PathBuf, limit: u64, from_recent: bool) {
        self.visit_place = None;
        match self.find_open_buffer(|_, buffer| buffer.path() == Some(path.as_path())) {
            Some(id) => self.show(id),
            None => {
                let by = if self.runs_for_agent() {
                    Acted::Agent
                } else {
                    Acted::Person
                };
                self.visits.asked.push(AskedVisit {
                    path,
                    limit,
                    by,
                    from_recent,
                });
            }
        }
    }

    /// The first open buffer that `wanted` picks, by its id and itself, of those that show what
    /// they hold: none that the agent channel is still opening, as the channel checks what it
    /// may show before it shows anything (ADR 0085). Once shown, it is like any other.
    pub(super) fn find_open_buffer(
        &self,
        mut wanted: impl FnMut(BufferId, &Buffer) -> bool,
    ) -> Option<BufferId> {
        self.buffers()
            .find(|(id, buffer)| !buffer.agent_pending() && wanted(*id, buffer))
            .map(|(id, _)| id)
    }

    /// Asks the host to look for the first of `visit`'s places that holds a file, off the UI
    /// thread, and to visit it at its line, or to say `visit.missing` (ADR 0334).
    pub fn request_first_visit(&mut self, visit: FirstVisit) {
        self.visits.firsts.push(visit);
    }

    /// The looks [`Editor::request_first_visit`] asked for, for the host to start.
    pub fn take_first_visits(&mut self) -> Vec<FirstVisit> {
        std::mem::take(&mut self.visits.firsts)
    }

    /// The visits commands asked for, for the host to start.
    pub fn take_visits(&mut self) -> Vec<(PathBuf, u64)> {
        self.take_asked_visits()
            .into_iter()
            .map(|visit| (visit.path, visit.limit))
            .collect()
    }

    /// [`Editor::take_visits`], with who asked each and whether from the recent files.
    pub fn take_asked_visits(&mut self) -> Vec<AskedVisit> {
        std::mem::take(&mut self.visits.asked)
    }

    /// Remembers that the file at `path` held `bytes` when a load stopped before reading it, so
    /// that the next `C-x C-f` of it asks (ADR 0087).
    pub fn remember_large(&mut self, path: PathBuf, bytes: u64) {
        self.visits.large = Some((path, bytes));
    }

    /// The size the file at `path` had when a load stopped before it, if that is the one
    /// remembered.
    pub fn large_file(&self, path: &Path) -> Option<u64> {
        self.visits
            .large
            .as_ref()
            .filter(|(large, _)| large == path)
            .map(|(_, bytes)| *bytes)
    }

    /// Takes the large file remembered, as a question about it is answered.
    pub fn take_large(&mut self) -> Option<(PathBuf, u64)> {
        self.visits.large.take()
    }

    /// Asks the host to visit `path` in the selected window, as [`Editor::request_visit`]
    /// does, and once it shows, to go to `line`, from 1, and `column`, in characters from 0,
    /// each as far as the text goes, with the place before on the mark ring.
    pub fn request_visit_at(&mut self, path: PathBuf, limit: u64, line: usize, column: usize) {
        self.request_visit_at_column(path, limit, line, VisitColumn::Chars(column));
    }

    /// As [`Editor::request_visit_at`], with the column as `column` counts it (ADR 0138).
    pub fn request_visit_at_column(
        &mut self,
        path: PathBuf,
        limit: u64,
        line: usize,
        column: VisitColumn,
    ) {
        // As a jump into a buffer newly shown, unless the same window showed the file already.
        let (window, shown) = self.current();
        let was = (window.id(), shown.path() == Some(path.as_path()));
        self.request_visit(path.clone(), limit);
        let fresh = !was.1 || self.window().id() != was.0;
        self.visit_place = Some((path, line, column, fresh, self.window().id()));
        let (_, buffer) = self.current();
        let shown = buffer.path() == Some(self.visit_place_path()) && buffer.loading().is_none();
        if shown {
            let id = self.windows[self.selected].buffer();
            self.go_to_visit_place(id);
        }
    }

    fn visit_place_path(&self) -> &Path {
        self.visit_place
            .as_ref()
            .map_or(Path::new(""), |(path, ..)| path)
    }

    /// Goes to the place a visit asked for, in the window showing `id`, if `id` visits its file
    /// and has loaded, or has loaded as far as the line.
    pub(super) fn go_to_visit_place(&mut self, id: BufferId) {
        let Some((path, line, column, fresh, window)) = &self.visit_place else {
            return;
        };
        let Some(buffer) = self.buffer(id) else {
            return;
        };
        if buffer.path() != Some(path.as_path()) {
            return;
        }
        let text = buffer.text();
        let row = line.saturating_sub(1);
        // The whole line has come, or the file has.
        if buffer.loading().is_some() && row + 1 >= text.line_count() {
            return;
        }
        let offset = column_offset(text, row, *column);
        let (fresh, asked) = (*fresh, *window);
        self.visit_place = None;
        let index = self
            .window_index(asked)
            .filter(|index| self.windows[*index].buffer() == id)
            .unwrap_or(self.selected);
        if index >= self.tiled_count() || self.windows[index].buffer() != id {
            return;
        }
        let display = self.buffer(id).map(Buffer::display);
        let target = display.map_or(offset, |display| {
            crate::motion::cluster_start(&display, offset)
        });
        self.land_primary(index, target, fresh);
    }

    /// Has the first window that shows `id` go to `place`, a line from 1 and a column in
    /// characters from 0, each as far as the text goes, once the text has come: for the files a
    /// command line names, asked in its order, which may not show before the person goes to
    /// them (ADR 0394).
    pub fn go_once_shown(&mut self, id: BufferId, place: Option<(usize, usize)>) {
        self.visits.places.push((id, place));
    }

    /// `dropped` turned out to be the very file `kept` holds, and goes: of two that one command
    /// line named, the place of the one named first stays, whichever loaded first (ADR 0394).
    pub fn named_as_one(&mut self, dropped: BufferId, kept: BufferId) {
        let places = &mut self.visits.places;
        let at = |id| places.iter().position(|(other, _)| *other == id);
        let (Some(from), to) = (at(dropped), at(kept)) else {
            return;
        };
        if let Some(to) = to.filter(|to| from < *to) {
            places[to].1 = places[from].1;
            places.swap(from, to);
        }
        places.retain(|(other, _)| *other != dropped);
    }

    /// Goes to the place `id` was opened at, if no window has yet, a tiled one shows it, and its
    /// text has come as far as the line.
    pub(super) fn go_to_opened_place(&mut self, id: BufferId) {
        let Some(at) = (self.visits.places.iter()).position(|(other, _)| *other == id) else {
            return;
        };
        let Some(buffer) = self.buffer(id) else {
            self.visits.places.remove(at);
            return;
        };
        let Some(index) = (0..self.tiled_count()).find(|at| self.windows[*at].buffer() == id)
        else {
            return;
        };
        let Some((line, column)) = self.visits.places[at].1 else {
            if buffer.loading().is_none() {
                self.visits.places.remove(at);
            }
            return;
        };
        let (text, row) = (buffer.text(), line.saturating_sub(1));
        if buffer.loading().is_some() && row + 1 >= text.line_count() {
            return;
        }
        let offset = column_offset(text, row, VisitColumn::Chars(column));
        let target = crate::motion::cluster_start(&buffer.display(), offset);
        self.visits.places.remove(at);
        self.land_primary(index, target, true);
    }

    /// Leaves the primary cursor of the window at `index` alone at `target`, a cluster's start,
    /// with the place before on the mark ring unless a region shows or it does not move, as
    /// avy's jumps do (ADR 0116), and the window following it as after a jump, centered on it
    /// if it was out of view or `fresh`, a buffer the jump put in the window (ADR 0317).
    pub(super) fn land_primary(&mut self, index: usize, target: usize, fresh: bool) {
        let selections = &mut self.windows[index].selections;
        let from = selections.primary().cursor;
        if !selections.mark_active().is_active() && from != target {
            selections.push_primary_mark(from);
        }
        selections.keep_primary();
        selections.move_primary(target);
        self.follow_jump_at(index, fresh);
    }
}

/// The device and inode of the file `buffer` last loaded or saved, where the system gave them.
pub(super) fn file_identity(buffer: &Buffer) -> Option<(u64, u64)> {
    buffer.baseline()?.file?.identity
}

/// The offset of `column` on the line `row`, from 0, each as far as the text goes. O(log n),
/// as the line may be 16 MiB long.
pub(super) fn column_offset(text: &Rope, row: usize, column: VisitColumn) -> usize {
    let row = row.min(text.line_count().saturating_sub(1));
    let (start, end) = (text.line_start(row), text.line_end(row));
    let offset = match column {
        VisitColumn::Chars(chars) => {
            text.char_to_offset(text.offset_to_char(start).saturating_add(chars))
        }
        VisitColumn::Utf8(bytes) => {
            text.clip_offset(start.saturating_add(bytes).min(end), Bias::Left)
        }
        VisitColumn::Utf16(units) => {
            text.utf16_to_offset(text.offset_to_utf16(start).saturating_add(units))
        }
    };
    offset.min(end)
}

#[cfg(test)]
mod tests;
