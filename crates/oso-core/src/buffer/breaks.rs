//! A buffer's breakpoints (ADR 0371): set and asked for by row, and following each edit, undo and
//! reload as it commits, with the text a program was built from (`built`).
//!
//! Must not depend on: `editor` or `window`, or a debugger; the host asks and tells.
//!
//! - A load is no edit: the breakpoints keep their rows, within the text, and the text built from is
//!   not known any more.
//! - Nothing here is saved, and `Debug` output has no text.

use super::Buffer;
use super::highlighting::splice_of;
use crate::breakpoint::{Breakpoints, Trail, Unplaced};
use crate::rope::Rope;
use crate::selection::OffsetEdit;
use crate::syntax::Splice;

mod built;
#[cfg(test)]
mod tests;

pub(crate) use built::BuiltStamp;
pub(super) use built::Kept;

/// What a buffer knows for a debugger.
#[derive(Clone)]
pub(super) struct Breaks {
    points: Breakpoints,
    /// The text a program was built from, or why it is not known.
    built: Result<Kept, Unplaced>,
    /// How many times a text was to be kept, so that what is said of an older one is dropped.
    builds: u64,
}

impl Default for Breaks {
    fn default() -> Self {
        Self {
            points: Breakpoints::default(),
            built: Err(Unplaced::NoText),
            builds: 0,
        }
    }
}

impl Breaks {
    /// Whether an edit has anything to move.
    fn follows(&self) -> bool {
        !self.points.is_empty() || self.built.is_ok()
    }

    /// A text of `lines` lines came in no edit, all of it if `done`.
    pub(super) fn loaded(&mut self, lines: usize, done: bool) {
        self.let_built_go(Unplaced::Loaded);
        if done {
            self.points.fit(lines);
        }
    }

    fn follow(&mut self, trail: &Trail, old: &Rope, new: &Rope) {
        self.points.follow(trail, old, new);
        if let Ok(built) = &mut self.built
            && !built.text.push(trail)
        {
            self.built = Err(Unplaced::TooManyEdits);
        }
    }
}

impl Buffer {
    /// The rows of its breakpoints, from 0, in order.
    pub fn breakpoints(&self) -> &[usize] {
        self.breaks.points.rows()
    }

    /// Sets a breakpoint on the line `row`, or takes away the one there. Returns whether one is
    /// there now; `None` in an internal buffer, past the text, or past 1,000 of them.
    pub fn toggle_breakpoint(&mut self, row: usize) -> Option<bool> {
        if self.internal || row >= self.text.line_count() {
            return None;
        }
        self.breaks.points.toggle(row)
    }

    /// Sets breakpoints on `rows`, in order, in place of any there, each within the text.
    pub(crate) fn set_breakpoints(&mut self, rows: Vec<usize>) {
        self.breaks.points.set(rows, self.text.line_count());
    }

    /// What follows a crossing's steps as they are applied, if anything has to.
    pub(super) fn follow_breaks(&self) -> Option<Trail> {
        self.breaks.follows().then(|| Trail::new(self.text.len()))
    }

    /// The text `old` became the text now by one edit.
    pub(super) fn breaks_edited(&mut self, step: &[OffsetEdit], old: &Rope) {
        if self.breaks.follows() {
            let mut trail = Trail::new(old.len());
            trail.push(&splices(step));
            self.breaks.follow(&trail, old, &self.text);
        }
    }

    /// The text `old` became the text now by a crossing that `trail` followed. With none, a
    /// breakpoint was set while it went on, and lines are found by their text alone.
    pub(super) fn breaks_crossed(&mut self, trail: Option<Trail>, old: &Rope) {
        if self.breaks.follows() {
            let trail = trail.unwrap_or_else(|| Trail::whole(old.len(), self.text.len()));
            self.breaks.follow(&trail, old, &self.text);
        }
    }
}

/// `step` as a batch of splices.
pub(super) fn splices(step: &[OffsetEdit]) -> Vec<Splice> {
    step.iter().map(splice_of).collect()
}
