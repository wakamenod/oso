//! The view of the tests that failed in a run (ADR 0361, step 4e): `*tests: NAME*`, which takes the
//! place of the run's output in its window, and the code window that follows it.
//!
//! Must not depend on: `command` or `keymap`, the host's threads or files, or how a tool names a
//! test; the host writes the text and says which part of it is which test.
//!
//! - A run has one, written once it ended and gone from its keys as the next begins. It is of
//!   [`Mode::Tests`], withheld from agents as the output is.
//! - One window shows the view or the output, and either in the other's place keeps the record by
//!   which `q` puts the window back.
//! - A window keeps the output if the person moved in it: not if it stands at the start, at the end, or
//!   where oso put it as it went to an error (the author, 2026-12-31).
//! - The code window that follows is noted as it was at the first move, for `q`. Once the person
//!   goes to that window, what it shows is theirs and the note goes.

use std::ops::Range;

use super::{Editor, Run};
use crate::buffer::{BufferId, Mode};
use crate::editor::marked::Added;
use crate::selection::SelectionSet;
use crate::syntax::Highlight;
use crate::window::{Place, WindowId};

/// The most bytes of a view.
const MAX_VIEW: usize = 8 * 1024 * 1024;

/// The tests that failed in a run, as text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunView {
    pub text: String,
    /// Bytes of the text drawn in a face, in order, none over another.
    pub marks: Vec<(Range<usize>, Highlight)>,
    /// The tests, in order.
    pub failures: Vec<RunFailure>,
}

/// A test in a [`RunView`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunFailure {
    /// Where its part of the text begins; it ends where the next one's does.
    pub start: usize,
    /// Its place, by its number in [`Editor::run_places`], if it has one.
    pub place: Option<usize>,
    /// What the output's line that tells of it holds, to find it there.
    pub line: String,
}

/// The view of a run.
#[derive(Debug)]
pub(super) struct Shown {
    buffer: BufferId,
    /// `None` while another run goes on.
    failures: Option<Vec<RunFailure>>,
}

/// A window of a run's output that oso moved, with where it stood after that: its cursor, and what it showed.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Put {
    window: WindowId,
    cursor: usize,
    top: (usize, u32),
}

impl Put {
    fn of(window: &crate::window::Window) -> Self {
        Self {
            window: window.id(),
            cursor: window.selections.primary().cursor,
            top: (window.scroll().start, window.vscroll()),
        }
    }
}

/// The code window that follows a view, as it was before.
#[derive(Debug)]
pub(super) struct Followed {
    /// The window of the view.
    from: WindowId,
    window: WindowId,
    buffer: BufferId,
    place: Place,
}

impl Run {
    /// Whether `buffer` is its output's, or its view's.
    pub(super) fn has(&self, buffer: BufferId) -> bool {
        self.buffer == buffer || self.view.as_ref().is_some_and(|view| view.buffer == buffer)
    }

    /// The view that the run before left, for this one to write in.
    pub(super) fn emptied(view: Option<Shown>) -> Option<Shown> {
        view.map(|view| Shown {
            failures: None,
            ..view
        })
    }
}

impl Editor {
    fn run_with(&self, buffer: BufferId) -> Option<&Run> {
        self.runs.kept.iter().find(|run| run.has(buffer))
    }

    /// The output of the run whose output or view `buffer` is.
    pub fn run_output(&self, buffer: BufferId) -> Option<BufferId> {
        self.run_with(buffer).map(|run| run.buffer)
    }

    /// The view of the run whose output or view `buffer` is, if it was written since the run began.
    pub fn run_view(&self, buffer: BufferId) -> Option<BufferId> {
        let view = self.run_with(buffer)?.view.as_ref()?;
        (view.failures.is_some() && self.buffer(view.buffer).is_some()).then_some(view.buffer)
    }

    fn failures_of(&self, buffer: BufferId) -> &[RunFailure] {
        (self.run_view(buffer).and_then(|_| self.run_with(buffer)))
            .and_then(|run| run.view.as_ref()?.failures.as_deref())
            .unwrap_or_default()
    }

    /// Writes the view of the run whose output is in `run`, and gives its buffer.
    pub fn write_run_view(&mut self, run: BufferId, view: RunView) -> Option<BufferId> {
        let at = self.runs.kept.iter().position(|of| of.buffer == run)?;
        let RunView {
            text,
            marks,
            mut failures,
        } = view;
        let old = self.runs.kept[at].view.as_ref().map(|view| view.buffer);
        let buffer = match old.filter(|id| self.buffer(*id).is_some()) {
            Some(buffer) => {
                self.set_internal_text(buffer, "");
                buffer
            }
            None => {
                let root = self.runs.kept[at].root.clone();
                self.add_buffer_of_run(&root, "tests", Mode::Tests)
            }
        };
        let added: Added = self.append_marked(buffer, &text, MAX_VIEW, &marks);
        // A text too long lost its start.
        failures.retain_mut(|failure| {
            let kept = failure.start.checked_sub(added.cut);
            failure.start = kept.unwrap_or(0);
            kept.is_some()
        });
        let first = failures.first().map_or(0, |failure| failure.start);
        self.runs.kept[at].view = Some(Shown {
            buffer,
            failures: Some(failures),
        });
        for index in 0..self.windows.len() {
            if self.windows[index].buffer() == buffer {
                self.windows[index].selections = SelectionSet::new(first);
            } else if let Some(place) = self.windows[index].places_mut().get_mut(buffer) {
                place.selections = SelectionSet::new(first);
            }
        }
        Some(buffer)
    }

    /// Shows `to` in the window `id`, the output or the view of the run whose other one it shows,
    /// for `q` to do what it would have done there. `false` if it shows neither.
    pub fn swap_run_buffer(&mut self, id: WindowId, to: BufferId) -> bool {
        let Some(index) = self.window_index(id) else {
            return false;
        };
        let from = self.windows[index].buffer();
        if !self.run_with(from).is_some_and(|run| run.has(to)) || self.buffer(to).is_none() {
            return false;
        }
        let records = self.windows[index].quit_restores_for(from, to);
        self.window_shows_unrecorded(index, to);
        self.windows[index].set_quit_restores(records);
        true
    }

    /// Whether the window `id`, which shows a run's output, may show the tests that failed in its place: the person did
    /// not move in it.
    pub fn leaves_output(&self, id: WindowId) -> bool {
        let Some(window) = self.window_by_id(id) else {
            return false;
        };
        let now = Put::of(window);
        let end = self.buffer(window.buffer()).map_or(0, |of| of.text().len());
        now.cursor == 0
            || now.cursor == end
            || (self.runs.kept.iter())
                .any(|run| run.buffer == window.buffer() && run.put.contains(&now))
    }

    /// Notes where the window at `index` stands, which oso just moved in the output of `run`, if it was `left` to oso before.
    pub(super) fn note_put(&mut self, run: BufferId, index: usize, left: bool) {
        let put = Put::of(&self.windows[index]);
        if let Some(run) = self.runs.kept.iter_mut().find(|of| of.buffer == run) {
            run.put.retain(|of| of.window != put.window);
            if left {
                run.put.push(put);
            }
        }
    }

    /// Goes to the test of the error that was gone to last in `run`, in the windows that show its view, but not the selected one.
    pub fn go_to_failure_gone_to(&mut self, run: BufferId) {
        if let Some(place) = self.run_at(run) {
            self.go_to_failure_of(run, place);
        }
    }

    /// Goes to the first test in the windows that show `view` from its start, as one that never
    /// showed it does.
    pub fn go_to_first_failure(&mut self, view: BufferId) {
        let Some(first) = self.run_failure(view, 0).map(|failure| failure.start) else {
            return;
        };
        for window in &mut self.windows {
            if window.buffer() == view && window.selections.primary().cursor == 0 {
                window.selections = SelectionSet::new(first);
            }
        }
    }

    /// Puts the cursor of the window `id` alone at `offset` of what it shows, in view.
    pub fn put_in_window(&mut self, id: WindowId, offset: usize) {
        let Some(index) = self.window_index(id) else {
            return;
        };
        let end = (self.buffer(self.windows[index].buffer())).map_or(0, |of| of.text().len());
        self.windows[index].selections = SelectionSet::new(offset.min(end));
        self.in_other_window(index, |editor| editor.follow_jump_at(index, true));
    }

    /// Which of the tests in the view `buffer` the text at `offset` is of, by its number: the
    /// first above them all.
    pub fn run_failure_at(&self, buffer: BufferId, offset: usize) -> Option<usize> {
        let failures = self.failures_of(buffer);
        let after = failures.partition_point(|failure| failure.start <= offset);
        (!failures.is_empty()).then(|| after.saturating_sub(1))
    }

    /// The test `number` of the run whose output or view `buffer` is.
    pub fn run_failure(&self, buffer: BufferId, number: usize) -> Option<&RunFailure> {
        self.failures_of(buffer).get(number)
    }

    /// Goes to the test at `place` of the run whose output is `run` in the windows of its view, but
    /// the selected one, whose cursor is the person's.
    pub(super) fn go_to_failure_of(&mut self, run: BufferId, place: usize) {
        let Some(view) = self.run_view(run) else {
            return;
        };
        let at = (self.failures_of(run).iter()).find(|failure| failure.place == Some(place));
        let Some(start) = at.map(|failure| failure.start) else {
            return;
        };
        for index in 0..self.windows.len() {
            if index != self.selected && self.windows[index].buffer() == view {
                self.windows[index].selections = SelectionSet::new(start);
                self.in_other_window(index, |editor| editor.follow_jump_at(index, false));
            }
        }
    }

    /// Notes what the selected window shows and where it is, for `q` in the window `from` to
    /// put back, unless a move before did.
    pub fn note_followed(&mut self, from: WindowId) {
        let window = &self.windows[self.selected];
        let noted = (self.runs.followed.as_ref())
            .is_some_and(|of| of.from == from && of.window == window.id());
        if noted || window.id() == from {
            return;
        }
        self.runs.followed = Some(Followed {
            from,
            window: window.id(),
            buffer: window.buffer(),
            place: Place {
                selections: window.selections.clone(),
                scroll: window.scroll(),
                tail: false,
            },
        });
    }

    /// Lets go of that note once the person is in the window that followed.
    pub fn keep_followed_if_there(&mut self) {
        let here = self.windows[self.selected].id();
        self.runs.followed.take_if(|of| of.window == here);
    }

    /// Puts back what the window that followed the one `from` showed.
    pub fn put_followed_back(&mut self, from: WindowId) {
        let Some(of) = self.runs.followed.take_if(|of| of.from == from) else {
            return;
        };
        let Some(index) = self.window_index(of.window) else {
            return;
        };
        if self.buffer(of.buffer).is_none() {
            return;
        }
        if self.windows[index].buffer() != of.buffer {
            self.window_shows_unrecorded(index, of.buffer);
        }
        self.in_other_window(index, |editor| editor.restore_place(index, of.place));
    }
}

#[cfg(test)]
mod tests;
