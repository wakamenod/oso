//! What the windows show of the programs under the debugger (ADR 0371): what became of each breakpoint, the
//! rows of the marks, how long a program has run, and where it stands.
//!
//! Must not depend on: how a window or a header draws it.
//!
//! - A breakpoint is told of by its row in the text built from, as it was sent. One the program stops at on
//!   another line counts as not placed, and the line is said.
//! - Nothing is shown as not placed until the adapter has begun, as it has told of none before.
//! - The rows are worked out again only when a file with one, a breakpoint or what was told of it changed.
//! - The loop wakes for the time only while a program runs and oso's window is in sight.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use oso_core::buffer::BufferId;
use oso_core::editor::{DebugRows, DebugState, Debugged, Editor};
use oso_dap::answer;
use oso_dap::ask::FileBreakpoints;
use oso_dap::session::State;

use super::sessions::Live;
use super::window::{Calls, STEP};
use crate::app::App;
use crate::app::runs::clock::next_second;

/// The most bytes of an adapter's words on a breakpoint.
const MAX_WHY: usize = 512;

/// What the adapter told of one breakpoint.
#[derive(Debug, PartialEq, Eq)]
struct Told {
    /// The adapter's number for it.
    id: Option<i64>,
    /// Its row in the text built from, as it was sent.
    row: u32,
    fate: Fate,
}

#[derive(Debug, PartialEq, Eq)]
enum Fate {
    Placed,
    /// The program stops at this row instead.
    Elsewhere(u32),
    /// Why it is not placed.
    Not(String),
}

impl Fate {
    fn of(placed: &answer::Placed, asked: u32) -> Self {
        match (placed.verified, placed.row) {
            (true, Some(row)) if row != asked => Self::Elsewhere(row),
            (true, _) => Self::Placed,
            (false, _) => {
                let words = placed.words.as_deref().map(str::trim);
                let words = words.filter(|words| !words.is_empty());
                Self::Not(oso_dap::limits::shown(
                    words.unwrap_or("the debugger does not say why"),
                    MAX_WHY,
                ))
            }
        }
    }
}

/// What the adapter told of every breakpoint of a session, by file.
#[derive(Debug, Default)]
pub(super) struct Fates {
    files: HashMap<PathBuf, Vec<Told>>,
    /// How often any changed.
    changed: u64,
}

impl Fates {
    /// The adapter told of the breakpoints of `file`, one each in the order asked, or why of none.
    pub(super) fn placed(
        &mut self,
        file: &FileBreakpoints,
        told: &Result<Vec<answer::Placed>, String>,
    ) {
        let told = (file.rows().iter().enumerate())
            .map(|(at, row)| match told {
                Ok(placed) => placed.get(at).map_or_else(
                    || Told {
                        id: None,
                        row: *row,
                        fate: Fate::of(&answer::Placed::default(), *row),
                    },
                    |placed| Told {
                        id: placed.id,
                        row: *row,
                        fate: Fate::of(placed, *row),
                    },
                ),
                Err(why) => Told {
                    id: None,
                    row: *row,
                    fate: Fate::Not(oso_dap::limits::shown(why, MAX_WHY)),
                },
            })
            .collect();
        self.files.insert(file.path().to_owned(), told);
        self.changed += 1;
    }

    /// The adapter told anew of the breakpoint with `placed`'s number.
    pub(super) fn moved(&mut self, placed: &answer::Placed) {
        let Some(id) = placed.id else {
            return;
        };
        if let Some(told) = (self.files.values_mut().flatten()).find(|told| told.id == Some(id)) {
            told.fate = Fate::of(placed, told.row);
            self.changed += 1;
        }
    }

    /// Why the breakpoint sent for `row` of `path` is not placed there, if it is not.
    fn refused(&self, editor: &Editor, path: &Path, row: usize) -> Option<String> {
        let told = self.files.get(path)?;
        let told = told.iter().find(|told| told.row as usize == row)?;
        match &told.fate {
            Fate::Placed => None,
            Fate::Not(why) => Some(why.clone()),
            Fate::Elsewhere(row) => {
                let (now, _) = editor.line_since_built(path, *row as usize);
                Some(format!("the program stops at line {} instead", now + 1))
            }
        }
    }
}

/// What the rows shown last were worked out from.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Seen {
    breakpoints: u64,
    sessions: Vec<OfSession>,
    /// The buffer of each window of calls, with the row chosen in it.
    chosen: Vec<(BufferId, usize)>,
}

/// What is shown of a session.
#[derive(Debug, PartialEq)]
struct OfSession {
    number: u64,
    /// How often its breakpoints' fates changed.
    fates: u64,
    stands: Option<(PathBuf, usize)>,
    /// The place of the caller that the person went up to.
    caller: Option<(PathBuf, usize)>,
    /// The files shown, with their revisions.
    files: Vec<(BufferId, u64)>,
}

impl App {
    /// Has the windows show what is known of the programs now, if that changed.
    pub(super) fn show_debug_rows(&mut self) {
        if self.debugger.live.is_empty() && self.debugger.seen == Seen::default() {
            return;
        }
        let begun = |live: &&Live| !matches!(live.state(), State::Starting);
        let sessions = (self.debugger.live.iter().filter(begun))
            .map(|live| {
                let calls = (self.debugger.windows.iter()).find(|of| of.root == live.root());
                let caller = calls
                    .and_then(Calls::caller)
                    .filter(|_| live.stands().is_some());
                let path = |at: Option<&(PathBuf, usize)>| at.map(|(path, _)| path.clone());
                let (stands, called) = (path(live.stands()), path(caller));
                let mut files = self.editor.debugged_files(live.root(), stands.as_deref());
                files.extend(self.editor.debugged_files(live.root(), called.as_deref()));
                files.sort_unstable();
                files.dedup();
                OfSession {
                    number: live.number(),
                    fates: live.fates.changed,
                    stands: live.stands().cloned(),
                    caller: caller.cloned(),
                    files,
                }
            })
            .collect::<Vec<_>>();
        let seen = Seen {
            breakpoints: if sessions.is_empty() {
                0
            } else {
                self.editor.breakpoints_changed()
            },
            sessions,
            chosen: (self.debugger.windows.iter())
                .filter_map(|calls| Some((calls.buffer(), calls.chosen()?)))
                .collect(),
        };
        if seen == self.debugger.seen {
            return;
        }
        let mut rows: Vec<(BufferId, DebugRows)> = Vec::new();
        for of in &seen.sessions {
            let Some(live) = self
                .debugger
                .live
                .iter()
                .find(|live| live.number() == of.number)
            else {
                continue;
            };
            for (id, _) in &of.files {
                let refused = |path: &Path, row| live.fates.refused(&self.editor, path, row);
                let stands = (of.stands.as_ref()).map(|(path, row)| (path.as_path(), *row));
                let caller = (of.caller.as_ref()).map(|(path, row)| (path.as_path(), *row));
                let caller = self.editor.debug_rows(*id, caller, |_, _| None).stopped;
                let shown = self.editor.debug_rows(*id, stands, refused);
                rows.push((*id, DebugRows { caller, ..shown }));
            }
        }
        for (buffer, row) in &seen.chosen {
            let rows_of = DebugRows {
                caller: Some(*row),
                ..DebugRows::default()
            };
            rows.push((*buffer, rows_of));
        }
        self.debugger.seen = seen;
        if self.editor.set_debug_rows(rows) {
            self.request_redraw();
        }
    }

    /// Before the loop waits, and before it looks whether a header changed, which asks for the frame: tells
    /// the editor how each program does.
    pub(in crate::app) fn debugger_states_due(&mut self) {
        let now = Instant::now();
        self.calls_say_running(now);
        let programs = (self.debugger.live.iter())
            .map(|live| Debugged {
                root: live.root().to_owned(),
                state: match live.state() {
                    State::Starting => DebugState::Starts,
                    State::Running => DebugState::Runs {
                        seconds: now.saturating_duration_since(live.started).as_secs(),
                    },
                    State::Standing(_) => DebugState::Stands(live.stands().map(|(path, row)| {
                        (path.clone(), self.editor.line_since_built(path, *row).0)
                    })),
                    State::Ending(_) | State::Ended(_) => DebugState::Ends,
                },
            })
            .collect();
        self.editor.set_debugged(programs);
    }

    /// When the time in a header goes on by a second, or a window is to say that values are asked for.
    pub(in crate::app) fn debugger_clock_deadline(&self) -> Option<Instant> {
        if self.watch.out_of_sight() {
            return None;
        }
        let now = Instant::now();
        let asked = (self.debugger.windows.iter()).filter_map(|calls| Some(calls.asked()? + STEP));
        (self.debugger.live.iter())
            .filter(|live| matches!(live.state(), State::Running))
            .map(|live| next_second(live.started, now))
            .chain(asked)
            .min()
    }
}

#[cfg(test)]
mod tests;
