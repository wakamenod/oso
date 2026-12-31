//! What the windows and the headers show of a program under the debugger (ADR 0371): the line where it
//! stands, the breakpoints that were not placed and why, and how long it has run.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads, files or processes; the host says
//! what the debugger told.
//!
//! - A line is the one that the line of the text built from has now, and is worked out again as the text
//!   changes, so a mark goes with its line.
//! - Agents are told nothing of this: a picture for one leaves the marks out, and what is said at point is
//!   withheld.

use std::path::{Path, PathBuf};

use super::super::{Editor, aids::line_band, runs::in_root};
use crate::buffer::{Buffer, BufferId, Unplaced};
use crate::frame::CellRect;
use crate::window::{Screen, WindowId};

/// A mark of the debugger's at a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineMark {
    /// A breakpoint.
    Breakpoint,
    /// A breakpoint that the program being debugged does not stop at.
    NotPlaced,
    /// The program stands here.
    Stopped,
    /// The same, on a line with a breakpoint.
    StoppedAtBreakpoint,
}

impl LineMark {
    /// The mark of a line with a breakpoint if `broken`, one not placed if `refused`, where the program
    /// stands if `stopped`.
    pub(crate) const fn of(broken: bool, refused: bool, stopped: bool) -> Option<Self> {
        match (stopped, broken) {
            (true, true) => Some(Self::StoppedAtBreakpoint),
            (true, false) => Some(Self::Stopped),
            (false, true) if refused => Some(Self::NotPlaced),
            (false, true) => Some(Self::Breakpoint),
            (false, false) => None,
        }
    }
}

/// How a program under the debugger does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DebugState {
    /// It is being started.
    Starts,
    /// It runs, for as long since its start.
    Runs { seconds: u64 },
    /// It stands: in this file at this row now, if in one of its project.
    Stands(Option<(PathBuf, usize)>),
    /// It is being ended.
    Ends,
}

/// A program under the debugger, as the headers of the buffers of `root` say it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Debugged {
    pub root: PathBuf,
    pub state: DebugState,
}

/// The rows of a buffer, as they are now, that the debugger has something to show at.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DebugRows {
    pub stopped: Option<usize>,
    /// The line of the caller that the person went up to, or its row in `*debug*`.
    pub caller: Option<usize>,
    /// The breakpoints not placed, in order, each with why.
    pub refused: Vec<(usize, String)>,
    /// The values behind lines, by row, those of a row in the order that they show.
    pub values: Vec<(usize, Vec<LineValue>)>,
}

/// A variable and its value, behind a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineValue {
    pub name: String,
    pub value: String,
    /// Whether it had another one when the program stood before.
    pub changed: bool,
}

/// What is shown of the programs under the debugger.
#[derive(Debug, Default)]
pub(in crate::editor) struct Shown {
    programs: Vec<Debugged>,
    rows: Vec<(BufferId, DebugRows)>,
}

/// What a header says of a program under the debugger.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::editor) enum Says<'a> {
    Starts,
    Runs(u64),
    /// It stands in the file of the header's buffer.
    StandsHere,
    /// It stands in this file, at this row, or out of its project's files.
    Stands(Option<(&'a Path, usize)>),
    Ends,
}

impl Editor {
    /// Says how the programs under the debugger do. Whether anything changed.
    pub fn set_debugged(&mut self, programs: Vec<Debugged>) -> bool {
        let shown = &mut self.tools.debugging.shown;
        let changed = shown.programs != programs;
        shown.programs = programs;
        changed
    }

    /// Shows `rows` of the buffers they are given for, and nothing of any other. Whether anything changed.
    pub fn set_debug_rows(&mut self, rows: Vec<(BufferId, DebugRows)>) -> bool {
        let shown = &mut self.tools.debugging.shown;
        let changed = shown.rows != rows;
        shown.rows = rows;
        changed
    }

    /// The open files of `root` that have breakpoints, and that at `stopped`, each with its revision: the
    /// rows of the debugger's marks are the same as long as these are.
    pub fn debugged_files(&self, root: &Path, stopped: Option<&Path>) -> Vec<(BufferId, u64)> {
        (self.buffers())
            .filter(|(_, buffer)| {
                !buffer.breakpoints().is_empty() && in_root(buffer, root) || is_at(buffer, stopped)
            })
            .map(|(id, buffer)| (id, buffer.revision()))
            .collect()
    }

    /// The rows to show in the open file `id`: the one that the row `stopped` of the text built from has
    /// now, and the breakpoints with no row there or for whose row `refused` says why.
    pub fn debug_rows(
        &self,
        id: BufferId,
        stopped: Option<(&Path, usize)>,
        refused: impl Fn(&Path, usize) -> Option<String>,
    ) -> DebugRows {
        let Some((buffer, at)) = (self.buffer(id))
            .and_then(|buffer| Some((buffer, buffer.baseline()?.location.as_path())))
        else {
            return DebugRows::default();
        };
        let stopped = stopped
            .filter(|(path, _)| *path == at)
            .map(|(path, row)| self.line_since_built(path, row).0);
        let rows = buffer.breakpoints();
        let built = buffer.lines_as_built(rows);
        let refused = (rows.iter().zip(built))
            .filter_map(|(row, built)| {
                let why = match built {
                    Ok(built) => refused(at, built)?,
                    Err(why) => why.words().to_owned(),
                };
                Some((*row, why))
            })
            .collect();
        DebugRows {
            stopped,
            caller: None,
            refused,
            values: Vec::new(),
        }
    }

    /// The rows of `buffer` that the debugger has something to show at, if any.
    pub(in crate::editor) fn debug_rows_of(&self, buffer: BufferId) -> Option<&DebugRows> {
        let rows = &self.tools.debugging.shown.rows;
        (rows.iter().find(|(of, _)| *of == buffer)).map(|(_, rows)| rows)
    }

    /// Why the breakpoint on the line of the selected window's cursor was not placed, if it was not.
    pub fn breakpoint_not_placed_at_point(&self) -> Option<&str> {
        let (window, buffer) = self.current();
        let cursor = window.selections.primary().cursor;
        let row = buffer.text().offset_to_point(cursor).row;
        if buffer.is_lost_breakpoint(row) {
            return Some(Unplaced::Lost.words());
        }
        let rows = self.debug_rows_of(window.buffer())?;
        // One taken away or gone since is not told of.
        buffer.breakpoints().binary_search(&row).ok()?;
        let at = rows.refused.binary_search_by_key(&row, |(row, _)| *row);
        Some(&rows.refused.get(at.ok()?)?.1)
    }

    /// The cells of the band on the line of the tiled window `id` where a program stands, as `screen` shows
    /// it: every view row the line takes, or the one that hides it in a fold.
    pub fn stopped_line_cells(&self, id: WindowId, screen: &Screen) -> Option<CellRect> {
        self.debug_band(id, screen, |rows| rows.stopped)
    }

    /// As [`Self::stopped_line_cells`], of the line of the caller that the person went up to.
    pub fn caller_line_cells(&self, id: WindowId, screen: &Screen) -> Option<CellRect> {
        self.debug_band(id, screen, |rows| rows.caller)
    }

    fn debug_band(
        &self,
        id: WindowId,
        screen: &Screen,
        row: impl Fn(&DebugRows) -> Option<usize>,
    ) -> Option<CellRect> {
        let (window, buffer, regions) = self.window_in_tree(id)?;
        let row = row(self.debug_rows_of(window.buffer())?)?;
        line_band(display_row(buffer, row), regions.text, screen)
    }

    /// What the header of the selected window, which shows `id`, says of a program under the debugger: of
    /// its own project's, or else of one that stands anywhere.
    pub(in crate::editor) fn debugged_for(&self, id: BufferId) -> Option<Says<'_>> {
        let programs = &self.tools.debugging.shown.programs;
        // Most of the time there is none, and this is asked for each frame.
        if programs.is_empty() {
            return None;
        }
        let root = self.run_root(id);
        let stands = |of: &&Debugged| matches!(of.state, DebugState::Stands(_));
        let of = (programs.iter().find(|of| of.root == root))
            .or_else(|| programs.iter().find(stands))?;
        Some(match &of.state {
            DebugState::Starts => Says::Starts,
            DebugState::Runs { seconds } => Says::Runs(*seconds),
            DebugState::Ends => Says::Ends,
            DebugState::Stands(at) => {
                let at = at.as_ref().map(|(path, row)| (path.as_path(), *row));
                let here = |buffer| is_at(buffer, at.map(|(path, _)| path));
                if self.buffer(id).is_some_and(here) {
                    Says::StandsHere
                } else {
                    Says::Stands(at)
                }
            }
        })
    }
}

/// Whether `buffer` is the file at `path`, links followed.
fn is_at(buffer: &Buffer, path: Option<&Path>) -> bool {
    path.is_some_and(|path| (buffer.baseline()).is_some_and(|at| at.location == path))
}

/// The display line that has the line `row` of `buffer`, or that hides it in a fold.
pub(in crate::editor) fn display_row(buffer: &Buffer, row: usize) -> usize {
    let text = buffer.text();
    let start = text.line_start(row.min(text.line_count().saturating_sub(1)));
    buffer.drawn().offset_to_display_point(start).row
}

#[cfg(test)]
mod tests;
