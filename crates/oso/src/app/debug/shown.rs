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
use oso_core::editor::{DebugRows, DebugState, Debugged, Editor, LineValue};
use oso_dap::answer;
use oso_dap::ask::{Expression, FileBreakpoints};
use oso_dap::session::State;

use super::sessions::{Live, still_starts};
use super::window::{Calls, SLOW};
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
    condition: Option<Expression>,
    fate: Fate,
}

/// A breakpoint with a condition that a program stopped at.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Hit {
    /// The adapter's number for it.
    pub(super) id: Option<i64>,
    pub(super) condition: Expression,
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
        let untold = answer::Placed::default();
        let told = (file.points().iter().enumerate())
            .map(|(at, point)| {
                let (id, fate) = match told {
                    Ok(placed) => {
                        let placed = placed.get(at).unwrap_or(&untold);
                        (placed.id, Fate::of(placed, point.row))
                    }
                    Err(why) => (None, Fate::Not(oso_dap::limits::shown(why, MAX_WHY))),
                };
                Told {
                    id,
                    row: point.row,
                    condition: point.condition.clone(),
                    fate,
                }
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

    /// The breakpoint with a condition that a program stopped at: of those with the adapter's numbers `hit`, or if
    /// it said none, of those at the line `at` of the text built from. None if one of them has no condition, as
    /// the program would have stopped for that one alone.
    pub(super) fn hit(&self, hit: &[i64], at: Option<(&Path, usize)>) -> Option<Hit> {
        let is_here = |told: &&Told| {
            let row = match told.fate {
                Fate::Placed => told.row,
                Fate::Elsewhere(row) => row,
                Fate::Not(_) => return false,
            };
            at.is_some_and(|(_, at)| at == row as usize)
        };
        let of: Vec<&Told> = if hit.is_empty() {
            let there = at.and_then(|(path, _)| self.files.get(path));
            there.into_iter().flatten().filter(is_here).collect()
        } else {
            let is_hit = |told: &&Told| told.id.is_some_and(|id| hit.contains(&id));
            self.files.values().flatten().filter(is_hit).collect()
        };
        let mut all = of.iter().map(|told| (told.id, told.condition.clone()));
        let (id, first) = all.next()?;
        let condition = first.filter(|_| all.all(|(_, condition)| condition.is_some()))?;
        Some(Hit { id, condition })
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
    /// How often the values behind lines changed.
    values: u64,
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
                let (behind, values) = calls.map(Calls::behind).unwrap_or_default();
                let behind = behind.map(|rows| rows.path.as_path());
                files.extend(self.editor.debugged_files(live.root(), behind));
                files.sort_unstable();
                files.dedup();
                OfSession {
                    number: live.number(),
                    fates: live.fates.changed,
                    stands: live.stands().cloned(),
                    caller: caller.cloned(),
                    values,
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
                let values = self.values_now(live.root(), *id);
                let rows_of = DebugRows {
                    caller,
                    values,
                    ..shown
                };
                rows.push((*id, rows_of));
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

    /// The values behind the lines of the file `id`, by their rows now, for a program of `root`. A line that is
    /// another by now has none.
    fn values_now(&self, root: &Path, id: BufferId) -> Vec<(usize, Vec<LineValue>)> {
        let calls = (self.debugger.windows.iter()).find(|of| of.root == root);
        let Some(shown) = calls.and_then(|calls| calls.behind().0) else {
            return Vec::new();
        };
        let baseline = self.editor.buffer(id).and_then(|buffer| buffer.baseline());
        if baseline.is_none_or(|at| at.location != shown.path) {
            return Vec::new();
        }
        let now = |(row, values): &(usize, Vec<LineValue>)| {
            let (now, guessed) = self.editor.line_since_built(&shown.path, *row);
            (!guessed).then(|| (now, values.clone()))
        };
        let mut rows: Vec<_> = shown.rows.iter().filter_map(now).collect();
        rows.sort_by_key(|(row, _)| *row);
        rows
    }

    /// Before the loop waits, and before it looks whether a header changed, which asks for the frame: tells
    /// the editor how each program does.
    pub(in crate::app) fn debugger_states_due(&mut self) {
        let now = Instant::now();
        self.calls_say_running(now);
        if self.held_sizes_due().is_some() {
            self.size_terminals();
        }
        let slow =
            (self.debugger.live.iter_mut()).find(|live| slow_at(live).is_some_and(|at| now >= at));
        if let Some(live) = slow {
            live.said_slow = true;
            let said = still_starts(live.name());
            self.editor.echo_withheld_text(said);
        }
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
        let asked = (self.debugger.windows.iter()).filter_map(Calls::due);
        (self.debugger.live.iter())
            .filter(|live| matches!(live.state(), State::Running))
            .map(|live| next_second(live.started, now))
            .chain(asked)
            .chain(self.held_sizes_due())
            .chain(self.debugger.live.iter().filter_map(slow_at))
            .min()
    }
}

/// When it is to be said that the start of `live` takes long, unless it was, or the program has begun.
fn slow_at(live: &Live) -> Option<Instant> {
    (matches!(live.state(), State::Starting) && !live.said_slow).then(|| live.started + SLOW)
}

#[cfg(test)]
mod tests;
