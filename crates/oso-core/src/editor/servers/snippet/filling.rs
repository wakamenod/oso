//! A snippet being filled in, its copies at the cursors and the cursors that wait (ADR 0379).
//!
//! Must not depend on: `Editor`, `command` or `keymap`; it works on offsets alone.

use std::fmt;
use std::ops::Range;

use super::stops::{Moves, Next, Stops};
use crate::buffer::BufferId;
use crate::selection::{OffsetEdit, follow_sorted};
use crate::sum_tree::Bias;
use crate::window::WindowId;

/// A snippet being filled in. `Debug` says nothing of its text.
pub(in crate::editor) struct Filling {
    pub(super) window: WindowId,
    pub(super) buffer: BufferId,
    /// One for each cursor that got it, ascending and apart.
    pub(super) copies: Vec<Stops>,
    /// Cursors that are in no copy, ascending. They come back at the end.
    pub(super) waiting: Vec<usize>,
    /// The current stop's text is selected as when the cursors came to it.
    pub(super) untouched: bool,
    /// An edit elsewhere hid that selection.
    pub(super) hidden: bool,
    /// What the stops that are a choice offer, by the stop, ascending.
    pub(super) choices: Box<[(usize, Vec<String>)]>,
    /// The columns that the lines of empty stops alone on them get once the cursor comes there, by the
    /// stops' offsets, ascending, and the buffer's revision they were worked out at.
    pub(super) columns: (Option<u64>, Vec<(usize, usize)>),
}

impl fmt::Debug for Filling {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Filling").finish_non_exhaustive()
    }
}

impl Filling {
    pub(super) fn new(window: WindowId, buffer: BufferId, copies: Vec<Stops>) -> Self {
        Self {
            window,
            buffer,
            copies,
            waiting: Vec::new(),
            untouched: false,
            hidden: false,
            choices: Box::default(),
            columns: (None, Vec::new()),
        }
    }

    /// Has the cursors at `offsets` wait for the end too.
    pub(super) fn wait(&mut self, offsets: Vec<usize>) {
        if !offsets.is_empty() {
            self.waiting.extend(offsets);
            self.waiting.sort_unstable();
            self.waiting.dedup();
        }
    }

    /// The copy that `offset` is in, the later one where two meet.
    pub(super) fn copy_at(&self, offset: usize) -> Option<usize> {
        let past = (self.copies).partition_point(|copy| copy.whole().start <= offset);
        (past.saturating_sub(2)..past)
            .rev()
            .find(|&copy| self.copies[copy].holds(offset))
    }

    /// Whether `offset` is in what a copy covers or at an end of it.
    pub(super) fn covers(&self, offset: usize) -> bool {
        let past = (self.copies).partition_point(|copy| copy.whole().start <= offset);
        (self.copies[..past].last()).is_some_and(|copy| offset <= copy.whole().end)
    }

    /// What each copy covers.
    pub(super) fn wholes(&self) -> Vec<Range<usize>> {
        self.copies.iter().map(Stops::whole).collect()
    }

    /// The current stop's places in all copies, ascending.
    pub(in crate::editor::servers) fn current(&self) -> Vec<Range<usize>> {
        self.copies.iter().flat_map(Stops::current).collect()
    }

    /// Where the copies end, each at its last stop, and the cursors that wait, ascending.
    pub(super) fn ends(&mut self) -> Vec<Range<usize>> {
        let ends = (self.copies.iter_mut()).filter_map(|copy| match copy.next() {
            Next::End(end) => Some(end),
            Next::Stop => None,
        });
        let mut ends: Vec<usize> = ends.collect();
        ends.append(&mut self.waiting);
        ends.sort_unstable();
        ends.into_iter().map(|end| end..end).collect()
    }

    /// Whether every copy is where it ends, with no text there to go over.
    pub(super) fn is_over(&self) -> bool {
        self.copies.iter().all(Stops::is_over)
    }

    /// Whether `range` is in a place of the current stop.
    pub(super) fn stop_holds(&self, range: &Range<usize>) -> bool {
        self.copy_at(range.start).is_some_and(|copy| {
            (self.copies[copy].current())
                .any(|place| place.start <= range.start && range.end <= place.end)
        })
    }

    /// Whether `range` is a place of the current stop.
    pub(super) fn is_at(&self, range: &Range<usize>) -> bool {
        self.copy_at(range.start)
            .is_some_and(|copy| self.copies[copy].current().any(|place| place == *range))
    }

    /// What the stop that the copy holding `offset` is at offers, if it is a choice.
    pub(in crate::editor::servers) fn offers(&self, offset: usize) -> &[String] {
        let stop = self.copy_at(offset).map(|copy| self.copies[copy].at());
        let found = stop.and_then(|stop| {
            (self.choices)
                .binary_search_by_key(&stop, |(at, _)| *at)
                .ok()
        });
        found.map_or(&[], |found| &self.choices[found].1)
    }

    pub(super) fn leave_blanks(&mut self) {
        self.copies.iter_mut().for_each(Stops::leave_blanks);
    }

    /// The places not yet reached of the copies that `shown` shows some of.
    pub(super) fn ahead(&self, shown: &Range<usize>) -> impl Iterator<Item = Range<usize>> {
        let from = (self.copies).partition_point(|copy| copy.whole().end < shown.start);
        let end = shown.end;
        (self.copies[from..].iter())
            .take_while(move |copy| copy.whole().start <= end)
            .flat_map(Stops::ahead)
    }

    /// Goes to the next stop. Where all copies end, says where that is, with the cursors that waited;
    /// one that ends before the others, as an edit took a stop of it, has its cursor wait there.
    pub(super) fn next(&mut self) -> Option<Vec<Range<usize>>> {
        let mut ended = Vec::new();
        self.copies.retain_mut(|copy| match copy.next() {
            Next::Stop => true,
            Next::End(end) => {
                ended.push(end);
                false
            }
        });
        self.wait(ended);
        self.copies.is_empty().then(|| self.ends())
    }

    /// Goes to the stop before, in the copies that have one. False with none in any.
    pub(super) fn previous(&mut self) -> bool {
        let mut went = false;
        for copy in &mut self.copies {
            went |= copy.previous();
        }
        went
    }

    /// Whether each of `cursors` is where a copy ends.
    pub(super) fn are_ends(&self, cursors: &[usize]) -> bool {
        (cursors.iter()).all(|cursor| {
            (self
                .copies
                .binary_search_by_key(cursor, |copy| copy.whole().end))
            .is_ok()
        })
    }

    /// Drops the copies with none of `cursors`, ascending, in them. Whether one is left.
    pub(super) fn keep_at(&mut self, cursors: &[usize]) -> bool {
        self.copies.retain(|copy| {
            let from = cursors.partition_point(|&cursor| cursor < copy.whole().start);
            cursors.get(from).is_some_and(|&cursor| copy.holds(cursor))
        });
        !self.copies.is_empty()
    }

    /// Moves it through `edits`, which `moves` is of, as [`Stops::follow`] does. False if no copy is left.
    pub(super) fn follow(&mut self, moves: &Moves<'_>, edits: &[OffsetEdit]) -> bool {
        let mut touched = false;
        self.copies.retain_mut(|copy| {
            let went = copy.follow(moves);
            touched |= went == Some(true);
            went.is_some()
        });
        follow_sorted(&mut self.waiting, edits, Bias::Left);
        self.untouched &= !touched;
        self.hidden = self.untouched;
        !self.copies.is_empty()
    }
}
