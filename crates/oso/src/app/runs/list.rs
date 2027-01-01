//! The list of a run's errors and warnings (ADR 0361, step 2): `run-list-errors` opens it at once,
//! and its rows come from the look's thread, which finds their files.
//!
//! Must not depend on: how the list is drawn or previewed; the editor's list of places
//! (`XrefKind::Run`) does that, and withholds it from agents.
//!
//! - Errors come first, one row for a failure, then warnings, as the run told them. Notes, and
//!   what names no file under the root, have no row.
//! - A name that several files have gives a row for each, so none is guessed.
//! - A row says what the run said of the place: the rest of its line, else the line that heads it
//!   or, for a Python traceback, the one that ends it.
//! - A row picked is known by its number in the list, and goes nowhere once the run started again,
//!   when the numbers of its places mean others.
//! - At most [`MAX_ROWS`] rows are listed.

use std::path::{Path, PathBuf};

use oso_core::buffer::BufferId;
use oso_core::diagnostic::Severity;
use oso_core::editor::{ListedAt, RunPlace, RunSeverity, VisitColumn, XrefKind, XrefRow, XrefRows};
use oso_core::rope::Rope;
use oso_core::window::WindowId;

use super::moved::{At, CHANGED};
use super::places::{self, Found, Want};
use super::{App, Looked, UserEvent};
use crate::git::printable;

/// The most rows listed.
const MAX_ROWS: usize = 2000;
/// The most of a path, and of a message, that a row shows, in characters.
const MAX_SHOWN: usize = 200;
/// How far from a place the line that says what is wrong is looked for, in lines.
const NEAR: usize = 100;

/// A list opened: where from, of which run, and the file of each row once they came.
#[derive(Debug)]
pub(super) struct Listing {
    look: u64,
    window: WindowId,
    shown: BufferId,
    run: BufferId,
    /// Which run its places are of.
    number: Option<u64>,
    rows: Vec<Row>,
}

/// A row's place: its number in the run, its path as written, its file, where it is now, and
/// whether it is an error's.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Row {
    place: usize,
    named: String,
    path: PathBuf,
    at: At,
    error: bool,
}

/// The rows of a list, from the look's thread.
#[derive(Debug)]
pub(crate) struct RunListed {
    look: u64,
    rows: Vec<Row>,
    shown: XrefRows,
}

/// `row`, of `place` in the run's `text`, as the list under `root` shows it.
fn shown_row(row: &Row, place: &RunPlace, text: &Rope, root: &Path) -> XrefRow {
    let mut text = said(text, place);
    if row.at.changed {
        // Before the message, which is often cut at the row's end.
        text = format!("{CHANGED} \u{b7} {text}");
    }
    let from_root = row.path.strip_prefix(root).unwrap_or(&row.path);
    XrefRow {
        shown: printable(&from_root.to_string_lossy(), MAX_SHOWN).into(),
        path: row.path.clone(),
        line: row.at.line,
        at: ListedAt::File {
            column: column(place),
        },
        text: text.into(),
        said: Some(if row.error {
            Severity::Error
        } else {
            Severity::Warning
        }),
    }
}

impl App {
    /// `run-list-errors`: opens the list for the last run of the root of `buffer`.
    pub(super) fn list_errors(&mut self, buffer: BufferId) {
        let Some(run) = self.last_run(buffer) else {
            return self.no_run();
        };
        let mut groups = self.errors(run);
        let errors = groups.len();
        let kept = self.editor.run_places(run);
        groups.extend(
            (kept.iter().enumerate())
                .filter(|(_, place)| place.severity == RunSeverity::Warning)
                .map(|(at, _)| vec![at]),
        );
        if groups.is_empty() {
            return self.no_errors(run);
        }
        let Some(text) = self.editor.buffer(run).map(|of| of.text().clone()) else {
            return;
        };
        let kept = kept.to_vec();
        let Some((named, base, mut settler)) = self.look_from(run, groups) else {
            return;
        };
        let root = base.root.clone();
        let looked = self.look_on_thread(move |look, stopped| {
            let mut rows = Vec::new();
            let mut cut = false;
            places::each(&named, &base, false, stopped, |number, found| {
                for path in found.paths {
                    rows.push(Row {
                        place: found.place,
                        named: found.named.clone(),
                        at: settler.settle(found.place, &path),
                        path,
                        error: number < errors,
                    });
                }
                cut = rows.len() > MAX_ROWS;
                !cut
            });
            rows.truncate(MAX_ROWS);
            let shown = (rows.iter())
                // Each row has its place: only those kept were taken.
                .map(|row| shown_row(row, &kept[row.place], &text, &base.root))
                .collect();
            UserEvent::RunListed(RunListed {
                look,
                rows,
                shown: XrefRows::new(look, shown, cut),
            })
        });
        let Some(look) = looked else {
            return;
        };
        let window = self.editor.window();
        let (window, shown) = (window.id(), window.buffer());
        let opened = (self.dispatcher).list_xrefs(&mut self.editor, XrefKind::Run, look, root);
        if opened.is_some() {
            self.runs.listing = Some(Listing {
                look,
                window,
                shown,
                run,
                number: self.editor.run_number(run),
                rows: Vec::new(),
            });
        }
    }

    /// The rows of a list came.
    pub(in crate::app) fn run_errors_listed(&mut self, listed: RunListed) {
        if let Some(listing) = &mut self.runs.listing
            && listing.look == listed.look
        {
            listing.rows = listed.rows;
            self.editor.xref_listed(listed.shown);
            self.request_redraw();
        } else {
            self.freer.free(listed);
        }
    }

    /// `run-go-to-listed`: goes to the row that the list took.
    pub(super) fn go_to_listed(&mut self) {
        let (row, listing) = (self.editor.take_xref_row(), self.runs.listing.take());
        let (Some(row), Some(listing)) = (row, listing) else {
            return self.editor.message("No error was picked");
        };
        let here = self.editor.window();
        if here.id() != listing.window || here.buffer() != listing.shown {
            return;
        }
        // By its number: two errors may be of one line, or say one place.
        let Some(row) = listing.rows.into_iter().nth(row) else {
            return;
        };
        let want = if row.error {
            Want::Error {
                forward: true,
                count: 1,
            }
        } else {
            Want::This
        };
        let looked = Looked {
            window: listing.window,
            shown: listing.shown,
            run: listing.run,
            number: listing.number,
            want,
            look: listing.look,
            received: self.dispatcher.received(),
            found: Some(Found {
                place: row.place,
                named: row.named,
                paths: vec![row.path],
                outside: false,
            }),
            lines: vec![row.at],
        };
        self.go_to_place(&looked, 0);
    }
}

fn column(place: &RunPlace) -> VisitColumn {
    VisitColumn::Chars(place.column.unwrap_or(1).saturating_sub(1))
}

/// What the run whose output is `text` said of `place`, on one line; nothing once that text is
/// gone.
pub(super) fn said(text: &Rope, place: &RunPlace) -> String {
    let Some(range) = place.range.clone().filter(|range| range.end <= text.len()) else {
        return String::new();
    };
    let row = text.offset_to_point(range.start).row;
    let line = |row: usize| {
        let end = text.line_end(row).min(text.line_start(row) + 4 * MAX_SHOWN);
        let end = text.clip_offset(end, oso_core::sum_tree::Bias::Left);
        text.slice(text.line_start(row)..end).to_string()
    };
    let heads = |line: &String| !line.starts_with([' ', '\t']) && !line.trim().is_empty();
    let rows = text.offset_to_point(text.len()).row;
    let above = || (row.saturating_sub(NEAR)..row).rev().map(line).find(heads);
    let mut below = (row + 1..=rows.min(row + NEAR)).map(line);
    let message = if place.trace.is_some_and(|trace| trace.last) {
        below.find(heads)
    } else {
        let end = text.line_end(row).min(range.end + 4 * MAX_SHOWN);
        let end = text.clip_offset(end, oso_core::sum_tree::Bias::Left);
        let rest = text.slice(range.end.min(end)..end).to_string();
        let rest = rest.trim_start_matches([':', ')', ',', ' ']).trim_end();
        if !rest.is_empty() {
            Some(rest.to_owned())
        } else if heads(&line(row)) {
            below.next()
        } else {
            above()
        }
    };
    printable(message.unwrap_or_default().trim(), MAX_SHOWN)
}

#[cfg(all(test, unix))]
#[path = "list_tests.rs"]
mod tests;
