//! A buffer's conflicts and smerge-mode (ADR 0335): the list a load or a scan found, moved
//! through edits, whether the mode is on, and when the host is asked to scan the text again.
//!
//! Must not depend on: threads or the host: a scan is asked for here and run elsewhere.
//!
//! - The list is in the text's order. An edit moves its markers' line starts as marks move; a
//!   conflict whose markers an edit broke stays in the list, and [`conflict::holds`] leaves it out
//!   wherever it is used.
//! - Once the mode was on, an edit that puts a marker at a line's start or takes one away, and
//!   every undo or redo, asks for a scan: the host runs [`conflict::scan`] on a copy of the text
//!   and gives the answer back with the revision it read.
//! - A buffer that may hold secrets never shows the mode, which agents see.

use super::Buffer;
use crate::conflict::{self, Conflict, HEAD, MARK};
use crate::rope::Rope;
use crate::secret::Verdict;
use crate::selection::{OffsetEdit, follow_offset};
use crate::sum_tree::Bias;

/// What a buffer knows of its conflicts.
#[derive(Clone, Debug, Default)]
pub(crate) struct Conflicts {
    list: Vec<Conflict>,
    /// smerge-mode is on.
    on: bool,
    /// The mode was on once, so edits that may bring conflicts back ask for a scan.
    watched: bool,
    /// A scan of the text is wanted.
    scan: bool,
}

impl Buffer {
    /// Whether smerge-mode is on: in a buffer judged ordinary only.
    pub fn smerge(&self) -> bool {
        self.conflicts.on && self.verdict() == Verdict::Ordinary
    }

    /// The conflicts found, in order, moved through the edits since; check each with
    /// [`conflict::holds`] before using it.
    pub fn conflicts(&self) -> &[Conflict] {
        &self.conflicts.list
    }

    /// Turns smerge-mode on or off by hand. On, it asks for a scan, which finds what the list
    /// lacks; off, it stays off until a load, a reload or the mode is turned on again.
    pub fn set_smerge(&mut self, on: bool) {
        let state = &mut self.conflicts;
        state.on = on;
        state.watched = on;
        state.scan = on;
    }

    /// Leaves out the conflicts that no longer hold, and turns the mode off once none is left.
    /// Returns how many are left.
    pub fn prune_conflicts(&mut self) -> usize {
        let text = &self.text;
        self.conflicts
            .list
            .retain(|found| conflict::holds(text, found));
        let left = self.conflicts.list.len();
        if left == 0 {
            self.conflicts.on = false;
        }
        left
    }

    /// Whether a scan is asked for, which [`Buffer::take_conflict_scan`] takes.
    pub fn wants_conflict_scan(&self) -> bool {
        self.conflicts.scan
    }

    /// The text and its revision, for a scan the buffer asked for, if it did; it is then no
    /// longer asked for.
    pub fn take_conflict_scan(&mut self) -> Option<(Rope, u64)> {
        let wanted = std::mem::take(&mut self.conflicts.scan);
        (wanted && self.verdict() == Verdict::Ordinary).then(|| (self.text.clone(), self.revision))
    }

    /// Takes what a scan of the text at `revision` found, if the text is still that one, and
    /// turns the mode on or off by it. Otherwise asks for another scan. Returns whether it took
    /// it.
    pub fn conflicts_scanned(&mut self, revision: u64, found: Vec<Conflict>) -> bool {
        let state = &mut self.conflicts;
        if revision != self.revision {
            state.scan = state.watched;
            return false;
        }
        state.on = !found.is_empty();
        state.watched |= state.on;
        state.list = found;
        true
    }

    /// Takes what a load or a reload found, and turns the mode on or off by it.
    pub(crate) fn loaded_conflicts(&mut self, found: Vec<Conflict>) {
        let state = &mut self.conflicts;
        state.on = !found.is_empty();
        state.watched = state.on;
        state.scan = false;
        state.list = found;
    }

    /// Asks for a scan, for a text that came in with no reading of its lines, as one carried
    /// by a restart.
    pub(crate) fn ask_conflict_scan(&mut self) {
        self.conflicts.scan = true;
        self.conflicts.watched = true;
    }

    /// Moves the list through `edits`, a batch in the old text's offsets, ascending, that made
    /// the text now in the buffer, and asks for a scan when one touches a marker's marks or takes
    /// one away, or puts a marker at a line's start, once the mode was on. Reads the lines the
    /// edits wrote, at most [`HEAD`] bytes each.
    pub(crate) fn follow_conflicts(&mut self, edits: &[OffsetEdit]) {
        if !self.conflicts.watched || edits.is_empty() {
            return;
        }
        let touched = edits.iter().any(|edit| {
            (self.conflicts.list.iter())
                .flat_map(|found| found.markers())
                .any(|(offset, _)| {
                    offset <= edit.start + edit.old_len && edit.start <= offset + MARK
                })
        });
        for found in &mut self.conflicts.list {
            found.upper = follow_offset(found.upper, edits, Bias::Right);
            found.base = (found.base).map(|base| follow_offset(base, edits, Bias::Right));
            found.middle = follow_offset(found.middle, edits, Bias::Right);
            found.lower = follow_offset(found.lower, edits, Bias::Right);
        }
        // Where each edit's new text is in the text now.
        let (mut old, mut new) = (0, 0);
        let written = edits.iter().any(|edit| {
            let start = edit.start - old + new;
            old += edit.old_len;
            new += edit.new_len;
            writes_marker(&self.text, start, edit.new_len)
        });
        if touched || written {
            self.conflicts.scan = true;
        }
    }

    /// An undo or a redo changed the text: once the mode was on, a scan is asked for.
    pub(crate) fn conflicts_crossed(&mut self) {
        if self.conflicts.watched {
            self.conflicts.scan = true;
        }
    }
}

/// Whether a line of the `len` bytes written at `start` of `text`, from the start of the line
/// they start on, starts with a marker.
fn writes_marker(text: &Rope, start: usize, len: usize) -> bool {
    let end = (start + len).min(text.len());
    let first = text.offset_to_point(start.min(text.len())).row;
    let last = text.offset_to_point(end).row;
    let mut head = String::with_capacity(HEAD);
    (first..=last).any(|row| {
        crate::diff::head_of(text, row, HEAD, &mut head);
        conflict::marker(head.as_bytes()).is_some()
    })
}
