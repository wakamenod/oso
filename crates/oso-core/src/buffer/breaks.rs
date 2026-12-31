//! A buffer's breakpoints (ADR 0371): set and asked for by row, and following each edit, undo and
//! reload as it commits, with the text a program was built from (`built`).
//!
//! Must not depend on: `editor` or `window`, or a debugger; the host asks and tells.
//!
//! - A load is no edit: each breakpoint's line is looked for in the new text by its mark, and the text built
//!   from is not known any more.
//! - Nothing here is saved, and `Debug` output has no text.

use super::Buffer;
use super::highlighting::splice_of;
use crate::breakpoint::{Breakpoints, Condition, KeptLine, Trail, Unplaced};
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
    /// Whether they, or the text of their lines, may have changed since that was last asked.
    changed: bool,
    /// Those of the text before the load that goes on.
    before: Option<Vec<KeptLine>>,
    /// The text a program was built from, or why it is not known.
    built: Result<Kept, Unplaced>,
    /// How many times a text was to be kept, so that what is said of an older one is dropped.
    builds: u64,
}

impl Default for Breaks {
    fn default() -> Self {
        Self {
            points: Breakpoints::default(),
            changed: false,
            before: None,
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

    /// The text `old` goes for one that comes in no edit.
    pub(super) fn loads(&mut self, old: &Rope) {
        if self.before.is_none() && !self.points.is_empty() {
            self.before = Some(self.points.kept(old));
        }
    }

    /// `text` came in no edit, all of it if `done`.
    pub(super) fn loaded(&mut self, text: &Rope, done: bool) {
        self.let_built_go(Unplaced::Loaded);
        if let Some(before) = self.before.take_if(|_| done) {
            self.points.find(&before, text);
            self.changed = true;
        }
    }

    fn follow(&mut self, trail: &Trail, old: &Rope, new: &Rope) {
        self.changed |= !self.points.is_empty();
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
        self.breaks.before = None; // Of a load that never ended.
        let set = self.breaks.points.toggle(row);
        self.breaks.changed |= set.is_some();
        set
    }

    /// The conditions of its breakpoints, each with the row of its breakpoint, in order.
    pub(crate) fn breakpoint_conditions(&self) -> &[(usize, Condition)] {
        self.breaks.points.conditions()
    }

    /// The condition of the breakpoint on `row`, if it has one.
    pub fn breakpoint_condition(&self, row: usize) -> Option<&Condition> {
        self.breaks.points.condition(row)
    }

    /// Gives the breakpoint on `row` `condition` in place of any it has, or none. Nothing happens if no
    /// breakpoint is there.
    pub fn set_breakpoint_condition(&mut self, row: usize, condition: Option<Condition>) {
        self.breaks.before = None; // Of a load that never ended.
        self.breaks.points.set_condition(row, condition);
        self.breaks.changed = true;
    }

    /// Whether the breakpoint on `row` is on a line that is not the one it was set on.
    pub(crate) fn is_lost_breakpoint(&self, row: usize) -> bool {
        self.breaks.points.is_lost(row)
    }

    /// Whether its breakpoints, or the text of their lines, may have changed since this was last asked.
    pub(crate) fn take_breaks_changed(&mut self) -> bool {
        std::mem::take(&mut self.breaks.changed)
    }

    /// Its breakpoints.
    pub(crate) fn breaks_points(&self) -> &Breakpoints {
        &self.breaks.points
    }

    /// Its breakpoints as they are kept while the file is not open: as a load goes on, those of the text before.
    pub(crate) fn kept_breakpoints(&self) -> Vec<KeptLine> {
        let before = (self.breaks.before.as_ref()).filter(|_| self.loading.is_some());
        before.map_or_else(|| self.breaks.points.kept(&self.text), Vec::clone)
    }

    /// Sets the breakpoints `lines`, in order, in place of any there, each where its line is found in the text.
    pub(crate) fn find_breakpoints(&mut self, lines: &[KeptLine]) {
        self.breaks.points.find(lines, &self.text);
        self.breaks.changed = true;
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
