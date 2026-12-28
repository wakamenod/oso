//! Showing the tests that failed in a run (ADR 0361, step 4e): the view in place of the output as the
//! run ends, the output in place of the view and back, and the code window that follows the view.
//!
//! Must not depend on: what the view says (`runs/view.rs`), or how a frame is drawn.
//!
//! - A window whose cursor is where the output came keeps up: it shows the view. One in which the
//!   person moved stays. With neither in view, tests that failed open the view, if the person is in
//!   the run's project; else the headers say it. Tests that passed never open a window.
//! - Only a move to another test in the view moves the code, not going to the view. What it opens
//!   without being asked is a file under the root, and one name for several files opens none.

use oso_core::buffer::{BufferId, Mode};
use oso_core::editor::VisitColumn;
use oso_core::window::WindowId;

use super::places::Want;
use super::results::Results;
use super::view::view;
use super::{App, Compiling, Looked, UserEvent};

/// The test that the cursor is at in a view: the window, the run's output and its number, and which.
pub(super) type AtFailure = (WindowId, BufferId, Option<u64>, usize);

/// Where the output tells of a test, from the look's thread.
#[derive(Debug)]
pub(crate) struct LineFound {
    window: WindowId,
    run: BufferId,
    number: Option<u64>,
    look: u64,
    at: Option<usize>,
}

impl App {
    /// The run `of`, whose output is in `run`, ended with `results`: writes its view, and shows it.
    pub(super) fn show_tested(&mut self, run: BufferId, of: &Compiling, results: &Results) {
        let places = self.editor.run_places(run);
        let view = view(&of.asked.command, results, of.started.elapsed(), places);
        let failed = !view.failures.is_empty();
        let Some(view) = self.editor.write_run_view(run, view) else {
            return;
        };
        let end = self.editor.buffer(run).map_or(0, |of| of.text().len());
        let mut in_view = false;
        for (id, cursor) in self.windows_of(run) {
            in_view = true;
            if cursor == 0 || cursor == end {
                self.editor.swap_run_buffer(id, view);
            }
        }
        let here = self.editor.tiled().0.buffer();
        if failed && !in_view && self.editor.run_root(here) == of.asked.root {
            self.show_output(view);
        }
        self.editor.go_to_first_failure(view);
    }

    /// `run-show`: the view of the run in `run` if it has one, else its output.
    pub(super) fn show_run(&mut self, run: BufferId) {
        let shown = self.editor.run_view(run).unwrap_or(run);
        // In the output's own window it stands in for it, and `q` closes that as before.
        if let Some((window, _)) = self.windows_of(run).first() {
            self.editor.swap_run_buffer(*window, shown);
        }
        self.show_output(shown);
        self.editor.go_to_first_failure(shown);
    }

    /// The windows that show the buffer `id`, each with its cursor.
    fn windows_of(&self, id: BufferId) -> Vec<(WindowId, usize)> {
        (self.editor.windows())
            .filter(|window| window.buffer() == id)
            .map(|window| (window.id(), window.selections.primary().cursor))
            .collect()
    }

    /// The run in `output` began: the windows of the run before's view show the output.
    pub(super) fn leave_view(&mut self, output: BufferId) {
        let views: Vec<WindowId> = (self.editor.windows())
            .filter(|window| {
                window.buffer() != output && self.editor.run_output(window.buffer()) == Some(output)
            })
            .map(oso_core::window::Window::id)
            .collect();
        for id in views {
            self.editor.swap_run_buffer(id, output);
        }
    }

    /// `run-toggle-output`: shows the output in place of the view in `window`, at its test, or back.
    pub(super) fn turn_run(&mut self, window: WindowId) {
        let Some((shown, cursor)) = (self.editor.window_by_id(window))
            .map(|window| (window.buffer(), window.selections.primary().cursor))
        else {
            return;
        };
        let Some(run) = self.editor.run_output(shown) else {
            return self.no_run();
        };
        if shown == run {
            match self.editor.run_view(run) {
                Some(view) => _ = self.editor.swap_run_buffer(window, view),
                None => self.editor.echo("This run told of no tests"),
            }
            return;
        }
        let failure = (self.editor.run_failure_at(shown, cursor))
            .and_then(|at| self.editor.run_failure(shown, at))
            .cloned();
        self.editor.swap_run_buffer(window, run);
        let Some(failure) = failure else {
            return;
        };
        let place = (failure.place).and_then(|at| self.editor.run_places(run).get(at));
        if let Some(range) = place.and_then(|place| place.range.clone()) {
            return self.editor.put_in_window(window, range.start);
        }
        let Some(text) = self.editor.buffer(run).map(|of| of.text().clone()) else {
            return;
        };
        let number = self.editor.run_number(run);
        self.look_on_thread(move |look, _| {
            UserEvent::RunLine(LineFound {
                window,
                run,
                number,
                look,
                at: text.to_string().find(&failure.line),
            })
        });
    }

    /// The look for a test's line in the output ended.
    pub(in crate::app) fn run_line_found(&mut self, found: &LineFound) {
        let newest = self.runs.newest.load(std::sync::atomic::Ordering::Acquire);
        let shows = (self.editor.window_by_id(found.window))
            .is_some_and(|window| window.buffer() == found.run);
        if found.look != newest || !shows || self.editor.run_number(found.run) != found.number {
            return;
        }
        match found.at {
            Some(at) => self.editor.put_in_window(found.window, at),
            None => self
                .editor
                .echo("The output kept no longer tells of this test"),
        }
        self.request_redraw();
    }

    /// Looks for the place of the test that the cursor went to in the view, if it did.
    pub(super) fn follow_failure(&mut self) {
        self.editor.keep_followed_if_there();
        let (window, buffer) = self.editor.current();
        let at = (buffer.mode() == Mode::Tests)
            .then(|| {
                let view = window.buffer();
                let run = self.editor.run_output(view)?;
                let cursor = window.selections.primary().cursor;
                let at = self.editor.run_failure_at(view, cursor)?;
                Some((window.id(), run, self.editor.run_number(run), at))
            })
            .flatten();
        let before = std::mem::replace(&mut self.runs.at_failure, at);
        let (Some(before), Some(at)) = (before, at) else {
            return;
        };
        if before == at || (before.0, before.1, before.2) != (at.0, at.1, at.2) {
            return;
        }
        match self.place_at_failure(at) {
            Some(place) => self.look_for_place(at.1, vec![vec![place]], Want::Follow),
            // What an earlier move still looks for is not wanted.
            None => _ = (self.runs.newest).fetch_add(1, std::sync::atomic::Ordering::AcqRel),
        }
    }

    fn place_at_failure(&self, at: AtFailure) -> Option<usize> {
        self.editor.run_failure(at.1, at.3)?.place
    }

    /// Shows the place found in the window that `RET` would open it in, the view staying selected.
    pub(super) fn follow_to(&mut self, looked: &Looked) {
        let (Some(found), [at]) = (&looked.found, looked.lines.as_slice()) else {
            return;
        };
        let [path] = found.paths.as_slice() else {
            return;
        };
        let place = self.editor.run_places(looked.run).get(found.place);
        let column = place.and_then(|place| place.column).unwrap_or(1);
        self.editor.go_to_run_place(looked.run, found.place);
        self.editor.leave_run_window();
        // With no other window there is none to show it in.
        if self.editor.window().id() == looked.window {
            return;
        }
        self.editor.note_followed(looked.window);
        (self.editor).request_visit_at_column(
            path.clone(),
            oso_core::load::UNASKED,
            at.line,
            VisitColumn::Chars(column - 1),
        );
        self.serve_files();
        self.editor.select_window(looked.window);
    }
}
