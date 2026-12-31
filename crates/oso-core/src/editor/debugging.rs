//! What commands ask of the host for the debugger (ADR 0371): starting a program with the build before
//! it, its steps and its end, and the window of its calls; and the buffers its output goes to.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads, files or processes; the host runs
//! the build, finds and starts the adapter, and reads what it sends.
//!
//! - An output's buffer, `*debug output: NAME*`, is internal, read-only and of [`Mode::DebugOutput`].
//!   It keeps its last 8 MiB, in whole lines, and in memory alone.
//! - It is withheld from agents before any text is in it, for as long as it lives.
//! - While the program is debugged, `C-x k` asks before the buffer goes, `C-x C-c` names it, and the host
//!   ends the session once it is gone.

use std::path::{Path, PathBuf};

use super::Editor;
use super::runs::in_root;
use super::shell_command::MAX_ASYNC_OUTPUT;
use crate::buffer::{Buffer, BufferId, Condition, Mode, Unplaced};
use crate::minibuffer::PromptId;

mod handed;
mod line_ends;
mod marks;
mod stops;
mod window;

use handed::Hands;
pub use handed::{Handed, HandedStop, SendStopped};
pub use line_ends::{LineEnd, LineEndCells};
use marks::Shown;
pub use marks::{DebugRows, DebugState, Debugged, LineMark, LineValue};
pub(super) use marks::{Says, display_row};
pub use stops::{DebugStop, DebugStops};

/// What a command asks of the host for the debugger.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DebugRequest {
    /// Debug the program that `line` names with its arguments, in the project `buffer` is in, once the
    /// build is known.
    Start { buffer: BufferId, line: String },
    /// Debug the test at the cursor of `buffer`; with `show`, show its line first.
    Test { buffer: BufferId, show: bool },
    /// The prompt for that line opened from `buffer`, in a trusted project: list the project's programs.
    Offer { buffer: BufferId, prompt: PromptId },
    /// Run `command` first for the program that waits for it, or nothing if it is empty.
    Build { command: String },
    /// The person said whether the program that waits was built from the files as they are.
    Made(bool),
    /// End the session that goes on for the program that waits.
    Replace,
    /// Have the program of the project `buffer` is in go on.
    Go { buffer: BufferId, by: DebugStep },
    /// End that program and its session.
    Quit { buffer: BufferId },
    /// Show that program's output, or that of the last one.
    ShowOutput { buffer: BufferId },
    /// Show the window of that program's calls.
    ShowWindow { buffer: BufferId },
    /// Do what `RET` does on the line `row` of the window's buffer `buffer`.
    Visit { buffer: BufferId, row: usize },
    /// Go to the caller of the call looked at, or back towards where the program stands.
    Climb { buffer: BufferId, up: bool },
    /// Show the output in the place of the window's buffer `buffer`, or that in the place of the output.
    TurnOutput { buffer: BufferId },
    /// Show or hide the program's threads in that window.
    TurnThreads { buffer: BufferId },
    /// Turn the values behind the lines of the code off or on.
    TurnLineValues,
    /// Look at the value of what is selected, or named under the cursor, in `buffer`.
    Look { buffer: BufferId },
    /// Work out the value of `text`, which can run code of the program.
    WorkOut { buffer: BufferId, text: String },
    /// Ask again for the value on the line `row` of the window's buffer `buffer`.
    AskAgain { buffer: BufferId, row: usize },
    /// Take the value on the line `row` of the window's buffer `buffer` away.
    Forget { buffer: BufferId, row: usize },
}

/// How a program under the debugger goes on, or stops.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DebugStep {
    /// Until a breakpoint or its end.
    Continue,
    /// To the next line, over calls.
    Over,
    /// To the next line, into a call.
    Into,
    /// Until the function returns.
    Out,
    /// Stop where it is.
    Pause,
}

/// A breakpoint for a program that was built.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuiltRow {
    /// Its row now.
    pub row: usize,
    /// Its row in the text the program was built from, or why it has none there.
    pub built: Result<usize, Unplaced>,
    pub condition: Option<Condition>,
}

/// The requests, and the sessions that go on.
#[derive(Debug, Default)]
pub(super) struct Debugging {
    requests: Vec<DebugRequest>,
    /// The outputs of the programs being debugged, in the order they began.
    going: Vec<BufferId>,
    /// How often the person set or took away breakpoints, or changed what else stops a program.
    changed: u64,
    stops: DebugStops,
    shown: Shown,
    hands: Hands,
}

impl Editor {
    /// Asks the host for `request`.
    pub fn request_debug(&mut self, request: DebugRequest) {
        self.tools.debugging.requests.push(request);
    }

    /// What commands asked of the host for the debugger, oldest first.
    pub fn take_debug_requests(&mut self) -> Vec<DebugRequest> {
        std::mem::take(&mut self.tools.debugging.requests)
    }

    /// Adds the buffer for the output of the programs debugged in the project at `root`.
    pub fn add_debug_output(&mut self, root: &Path) -> BufferId {
        self.add_buffer_of_run(root, "debug output", Mode::DebugOutput)
    }

    /// Adds `text` at the end of the output `id`, taking out the oldest lines past 8 MiB. Cursors at the
    /// end stay at the end. Nothing happens to another buffer.
    pub fn append_debug_output(&mut self, id: BufferId, text: &str) {
        if self.buffer(id).is_some_and(is_debug_output) {
            self.append_marked(id, text, MAX_ASYNC_OUTPUT, &[]);
        }
    }

    /// Empties the output `id` for another program. Nothing happens to another buffer.
    pub fn empty_debug_output(&mut self, id: BufferId) {
        if self.buffer(id).is_some_and(is_debug_output) {
            self.set_internal_text(id, "");
        }
    }

    /// The files of `root`, open or not, that have breakpoints, each by where it is, links followed: every
    /// breakpoint's row now, and in the text the program was built from, or why it has none there.
    pub fn breakpoints_as_built(&self, root: &Path) -> Vec<(PathBuf, Vec<BuiltRow>)> {
        (self.buffers())
            .filter(|(_, buffer)| !buffer.breakpoints().is_empty() && in_root(buffer, root))
            .filter_map(|(_, buffer)| {
                let rows = buffer.breakpoints();
                let built = buffer.lines_as_built(rows);
                let location = buffer.baseline()?.location.clone();
                let rows = (rows.iter().zip(built)).map(|(row, built)| BuiltRow {
                    row: *row,
                    built,
                    condition: buffer.breakpoint_condition(*row).cloned(),
                });
                Some((location, rows.collect()))
            })
            .chain(self.closed_as_built(root))
            .collect()
    }

    /// How often breakpoints were set or taken away by the person.
    pub fn breakpoints_changed(&self) -> u64 {
        self.tools.debugging.changed
    }

    pub(super) fn note_breakpoints_changed(&mut self) {
        self.tools.debugging.changed += 1;
    }

    /// The row that the line `row` of the text built from has now in the file at `location`, and whether
    /// that is a guess. It is `row` itself for a file not open, or whose text is not known.
    pub fn line_since_built(&self, location: &Path, row: usize) -> (usize, bool) {
        let at = |buffer: &Buffer| buffer.baseline().is_some_and(|at| at.location == location);
        let buffer = self.buffers().find(|(_, buffer)| at(buffer));
        let line = buffer.and_then(|(_, buffer)| buffer.lines_since_built(&[row]).ok()?.pop());
        line.map_or((row, false), |line| (line.row, !line.there))
    }

    /// Notes whether a program is debugged whose output is `id`: `C-x k` asks before the buffer goes, and
    /// `C-x C-c` names it. Nothing happens to another buffer.
    pub fn set_debugging(&mut self, id: BufferId, goes: bool) {
        let Some(buffer) = self.buffer_mut(id).filter(|buffer| is_debug_output(buffer)) else {
            return;
        };
        buffer.set_running(goes);
        self.tools.debugging.going.retain(|of| *of != id);
        if goes {
            self.tools.debugging.going.push(id);
        }
    }

    /// The outputs of the programs being debugged, still there, in the order they began.
    pub fn debug_sessions(&self) -> impl Iterator<Item = BufferId> + '_ {
        (self.tools.debugging.going.iter().copied()).filter(|id| self.buffer(*id).is_some())
    }
}

fn is_debug_output(buffer: &Buffer) -> bool {
    buffer.is_internal() && buffer.mode() == Mode::DebugOutput
}

#[cfg(test)]
mod tests;
