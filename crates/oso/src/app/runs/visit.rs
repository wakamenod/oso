//! Going to the errors and the places that a run named (ADR 0361): `next-error` and the others step
//! through the errors, and a place that a look found opens.
//!
//! Must not depend on: how a place is looked for (`runs/look.rs`, `runs/places.rs`), or how a frame is
//! drawn. What each of them may open, `runs.rs` says.

use std::sync::atomic::Ordering;

use oso_core::buffer::BufferId;
use oso_core::editor::VisitColumn;

use super::ended::failures;
use super::moved::CHANGED;
use super::places::Want;
use super::{App, Looked};

impl App {
    /// `next-error`, or back: `count` errors on in the run that `buffer` goes by.
    pub(super) fn step_errors(&mut self, buffer: BufferId, count: isize) {
        let Some(run) = self.last_run(buffer) else {
            return self.no_run();
        };
        let at = self.editor.run_at(run);
        let mut errors = self.errors(run);
        if errors.is_empty() {
            return self.no_errors(run);
        }
        let forward = count >= 0;
        match (at, forward) {
            (Some(at), true) => errors.retain(|calls| calls.iter().all(|call| *call > at)),
            (Some(at), false) => errors.retain(|calls| calls.iter().all(|call| *call < at)),
            (None, true) => {}
            (None, false) => errors.clear(),
        }
        if !forward {
            errors.reverse();
        }
        match count.unsigned_abs() {
            0 => {}
            count => self.look_for_place(run, errors, Want::Error { forward, count }),
        }
    }

    pub(super) fn first_error(&mut self, buffer: BufferId) {
        let Some(run) = self.last_run(buffer) else {
            return self.no_run();
        };
        let errors = self.errors(run);
        if errors.is_empty() {
            return self.no_errors(run);
        }
        let want = Want::Error {
            forward: true,
            count: 1,
        };
        self.look_for_place(run, errors, want);
    }

    /// The errors of the run in `run`, each the places it may be gone to at.
    pub(super) fn errors(&self, run: BufferId) -> Vec<Vec<usize>> {
        failures(self.editor.run_places(run))
    }

    pub(super) fn no_errors(&mut self, run: BufferId) {
        let going = self.shells.runs.iter().any(|of| of.buffer == run);
        self.editor.echo(if going {
            "The run named no error yet"
        } else {
            "The last run named no error"
        });
    }

    /// Goes to the place a look found, if the person is where they asked from and the run did not
    /// start again since.
    pub(in crate::app) fn run_place_looked(&mut self, looked: Looked) {
        let here = self.editor.window();
        if here.id() != looked.window
            || here.buffer() != looked.shown
            || looked.look != self.runs.newest.load(Ordering::Acquire)
        {
            return;
        }
        self.request_redraw();
        if self.ran_again(looked.run, looked.number) {
            return;
        }
        if looked.want == Want::Follow {
            return self.follow_to(&looked);
        }
        let Some(found) = &looked.found else {
            let first = Want::Error {
                forward: true,
                count: 1,
            };
            if looked.want == first && self.editor.run_at(looked.run).is_none() {
                self.editor.let_run_go(looked.run);
            }
            return self.editor.echo(looked.want.none());
        };
        match found.paths.as_slice() {
            [] => {}
            [_] => self.go_to_place(&looked, 0),
            _ => self.offer_files(looked),
        }
    }

    /// Whether another run than `number` writes in `run` now, which the echo area says.
    fn ran_again(&mut self, run: BufferId, number: Option<u64>) -> bool {
        let again = self.editor.run_number(run) != number;
        if again {
            self.editor.echo("The run started again; ask again");
        }
        again
    }

    /// Goes to the place that `looked` found, in the file `which` of those it found, unless its
    /// run started again since, as it may while a prompt is open.
    pub(super) fn go_to_place(&mut self, looked: &Looked, which: usize) {
        if self.ran_again(looked.run, looked.number) {
            return;
        }
        let Some(found) = &looked.found else {
            return;
        };
        let (Some(path), Some(at)) = (found.paths.get(which), looked.lines.get(which)) else {
            return;
        };
        let place = (self.editor.run_places(looked.run).get(found.place))
            .filter(|place| place.path == found.named)
            .map(|place| place.column);
        let Some(column) = place else {
            return;
        };
        self.editor.go_to_run_place(looked.run, found.place);
        if found.outside {
            self.editor.echo("This file is outside the run's project");
        } else if matches!(looked.want, Want::Error { .. }) {
            let errors = self.errors(looked.run);
            let nth = errors.partition_point(|calls| calls.iter().any(|call| *call <= found.place));
            let mut said = format!("Error {nth} of {}", errors.len());
            if at.changed {
                said = format!("{said} \u{b7} {CHANGED}");
            }
            self.editor.echo(said);
        } else if at.changed {
            self.editor.echo(format!("This file {CHANGED}"));
        }
        // From the failed tests, `M-,` goes back to what the code window showed before it followed.
        self.editor.put_followed_back(self.editor.window().id());
        self.editor.leave_run_window();
        let column = VisitColumn::Chars(column.unwrap_or(1) - 1);
        // `M-,` goes back to where the person was.
        (self.editor).xref_visit(path.clone(), oso_core::load::UNASKED, at.line, column);
        self.serve_files();
    }
}
