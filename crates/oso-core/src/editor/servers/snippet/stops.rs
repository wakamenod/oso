//! A snippet's stops as ranges of a buffer that follow its edits (ADR 0379).
//!
//! Must not depend on: `Editor`, `command` or `keymap`; it works on offsets alone.
//!
//! - A stop has a place, or several where the snippet gives it more than once: mirrors, a cursor at
//!   each. With several cursors each has a copy of the snippet, with [`Stops`] of its own.
//! - Text put in at the edge of a place the cursor is at goes in that place, and in those around it
//!   that end there too.
//!   At the edge of any other it stays outside, so that an argument typed is not in the next one.
//! - An edit that takes a place whole, but not of the current stop, drops it. One that takes a part
//!   of a place with text outside it drops it too if its stop has another, and else ends the
//!   snippet, as where the stops are is then a guess.
//! - An edit costs a search for each place, of which a copy has at most [`MAX_PLACES`], and one pass
//!   over the edits for all copies.

use std::ops::Range;

use crate::selection::OffsetEdit;
use crate::sum_tree::Bias;

/// The most places of a copy's stops, the end with them; mirrors past it stay as text. More than the
/// stops that a server's snippet is read with.
pub(super) const MAX_PLACES: usize = 128;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Place {
    range: Range<usize>,
    /// The stop it is of.
    stop: usize,
    /// Its place among the others in the text's order.
    rank: usize,
    /// The places around it, a bit for each.
    around: u128,
    /// An edit took it.
    gone: bool,
}

/// The stops of one copy of a snippet in a buffer, and the one the cursor is at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Stops {
    whole: Range<usize>,
    /// By stop, in the order the cursor goes to them, and then in the text's. The last stop is where
    /// the snippet ends.
    places: Vec<Place>,
    /// The last stop.
    last: usize,
    at: usize,
}

/// Where [`Stops::next`] leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Next {
    /// To the stop now current, with others or its own text to go on from.
    Stop,
    /// Here, where the snippet ends.
    End(usize),
}

/// How many places `stops` take in each copy at most, and how many the stop with the most has.
pub(super) fn places(stops: &[Vec<Range<usize>>]) -> (usize, usize) {
    let all: usize = stops.iter().map(Vec::len).sum();
    let most = stops.iter().map(Vec::len).max().unwrap_or(0);
    (all.min(MAX_PLACES), most.min(MAX_PLACES))
}

/// The places of `stops` that are kept, each with its stop: the first of every stop, and its mirrors
/// while there is room, but not one that touches another of its stop, as their cursors would meet.
/// The snippet ends at one place.
fn kept(stops: &[Vec<Range<usize>>]) -> Option<Vec<(usize, Range<usize>)>> {
    let last = stops.len().checked_sub(1)?;
    let mut room = MAX_PLACES.checked_sub(stops.len())?;
    let mut kept: Vec<(usize, Range<usize>)> = Vec::new();
    for (stop, places) in stops.iter().enumerate() {
        let from = kept.len();
        kept.push((stop, places.first()?.clone()));
        for place in places.iter().skip(1).filter(|_| stop != last) {
            let apart = |(_, other): &(usize, Range<usize>)| {
                place.end < other.start || other.end < place.start
            };
            if room > 0 && kept[from..].iter().all(apart) {
                kept.push((stop, place.clone()));
                room -= 1;
            }
        }
        kept[from..].sort_by_key(|(_, place)| place.start);
    }
    Some(kept)
}

impl Stops {
    /// `stops`, each its places in a snippet's text, once that text covers `whole`, with the first of
    /// them the current one. `None` with none, too many, or a place outside the text.
    pub(super) fn new(whole: Range<usize>, stops: &[Vec<Range<usize>>]) -> Option<Self> {
        let inside = |place: &Range<usize>| place.start <= place.end && place.end <= whole.len();
        if !stops.iter().flatten().all(inside) {
            return None;
        }
        let kept = kept(stops)?;
        let mut order: Vec<usize> = (0..kept.len()).collect();
        order.sort_by_key(|&index| (kept[index].1.start, kept[index].1.end, index));
        let mut ranks = vec![0; kept.len()];
        for (rank, index) in order.into_iter().enumerate() {
            ranks[index] = rank;
        }
        let places = (kept.iter().enumerate())
            .map(|(index, (stop, place))| Place {
                range: whole.start + place.start..whole.start + place.end,
                stop: *stop,
                rank: ranks[index],
                around: (kept.iter().enumerate())
                    .filter(|&(outer, (_, range))| holds((outer, range), (index, place)))
                    .fold(0, |around, (outer, _)| around | 1 << outer),
                gone: false,
            })
            .collect();
        Some(Self {
            whole,
            places,
            last: stops.len() - 1,
            at: 0,
        })
    }

    /// The places of `stop` that are left.
    fn of(&self, stop: usize) -> impl Iterator<Item = &Place> {
        let from = self.places.partition_point(|place| place.stop < stop);
        (self.places[from..].iter())
            .take_while(move |place| place.stop == stop)
            .filter(|place| !place.gone)
    }

    /// The places of the stop the cursor is at, in the text's order.
    pub(super) fn current(&self) -> impl Iterator<Item = Range<usize>> {
        self.of(self.at).map(|place| place.range.clone())
    }

    /// The stop the cursor is at.
    pub(super) fn at(&self) -> usize {
        self.at
    }

    /// The snippet's text.
    pub(super) fn whole(&self) -> Range<usize> {
        self.whole.clone()
    }

    /// The blanks put in before the current stop, an empty one, are not in it.
    pub(super) fn leave_blanks(&mut self) {
        for place in self.places.iter_mut().filter(|place| place.stop == self.at) {
            place.range.start = place.range.end;
        }
    }

    /// Whether the cursor is where the snippet ends, with no text there to go over.
    pub(super) fn is_over(&self) -> bool {
        self.at == self.last && self.current().all(|place| place.is_empty())
    }

    /// Whether a cursor at `offset` is still in the snippet: past its last character only while the
    /// current stop goes on there.
    pub(super) fn holds(&self, offset: usize) -> bool {
        self.whole.start <= offset
            && (offset < self.whole.end || self.current().any(|place| offset <= place.end))
    }

    /// The stops not yet reached, as they are in the text, each a part of its own: one with text
    /// that the current one or one before it has too is left out, as its frame would cross theirs,
    /// and so is an empty end after all of the text, which is no place to type in (ADR 0379).
    pub(super) fn ahead(&self) -> Vec<Range<usize>> {
        let end = self.whole.end..self.whole.end;
        let from = self.places.partition_point(|place| place.stop <= self.at);
        let mut ahead: Vec<Range<usize>> = (self.places[from..].iter())
            .filter(|place| !place.gone && (place.stop != self.last || place.range != end))
            .map(|place| place.range.clone())
            .filter(|place| {
                self.current()
                    .all(|current| place.end <= current.start || current.end <= place.start)
            })
            .collect();
        ahead.sort_by_key(|place| (place.start, place.end));
        let mut end = 0;
        ahead.retain(|place| {
            let apart = place.start >= end;
            if apart {
                end = place.end;
            }
            apart
        });
        ahead
    }

    /// Goes to the next stop, or to where the snippet ends.
    pub(super) fn next(&mut self) -> Next {
        if self.at < self.last {
            self.at = (self.at + 1..self.last)
                .find(|&stop| self.of(stop).next().is_some())
                .unwrap_or(self.last);
            if !self.is_over() {
                return Next::Stop;
            }
        }
        Next::End(
            self.current()
                .last()
                .map_or(self.whole.end, |place| place.end),
        )
    }

    /// Goes to the stop before. False with none, and then it stays.
    pub(super) fn previous(&mut self) -> bool {
        let before = (0..self.at).rfind(|&stop| self.of(stop).next().is_some());
        self.at = before.unwrap_or(self.at);
        before.is_some()
    }

    /// Moves the stops through the edits of `moves`. Says whether one touched the current stop, or
    /// `None` if the snippet ends.
    pub(super) fn follow(&mut self, moves: &Moves<'_>) -> Option<bool> {
        if moves.cuts(&self.whole) {
            return None;
        }
        let current: Vec<Place> = self.of(self.at).cloned().collect();
        let around = current.iter().fold(0, |all, place| all | place.around);
        let mut cut = Vec::new();
        for (index, place) in self.places.iter_mut().enumerate() {
            let grows = place.stop == self.at || around >> index & 1 == 1;
            if place.gone {
                continue;
            }
            if !grows && moves.takes(&place.range) {
                place.gone = true;
                continue;
            }
            if moves.cuts(&place.range) {
                place.gone = true;
                cut.push(place.stop);
                continue;
            }
            let (start, end) = if grows {
                at_edges(&place.range, &current)
            } else if !place.range.is_empty() {
                (Bias::Right, Bias::Left)
            } else if (current.iter())
                .any(|one| place.rank > one.rank && place.range.start == one.range.end)
            {
                // What is typed in the current stop goes before an empty one just after it.
                (Bias::Right, Bias::Right)
            } else {
                (Bias::Left, Bias::Left)
            };
            place.range = moves.of(place.range.start, start)..moves.of(place.range.end, end);
        }
        if cut.iter().any(|&stop| self.of(stop).next().is_none()) {
            return None;
        }
        let (start, end) = at_edges(&self.whole, &current);
        let whole = moves.of(self.whole.start, start)..moves.of(self.whole.end, end);
        // An empty stop at an end of the whole is not left outside by text put in there.
        for place in self.places.iter_mut().filter(|place| !place.gone) {
            place.range.start = place.range.start.clamp(whole.start, whole.end);
            place.range.end = place.range.end.clamp(whole.start, whole.end);
        }
        self.whole = whole;
        Some(current.iter().any(|place| moves.touches(&place.range)))
    }
}

/// How the ends of `range`, a place of the current stop or one around it, take text put in at them:
/// in `range` only where one of `current`, the current stop's places, reaches that end too.
fn at_edges(range: &Range<usize>, current: &[Place]) -> (Bias, Bias) {
    let start = if current.iter().any(|one| range.start == one.range.start) {
        Bias::Left
    } else {
        Bias::Right
    };
    let end = if current.iter().any(|one| range.end == one.range.end) {
        Bias::Right
    } else {
        Bias::Left
    };
    (start, end)
}

/// Whether the place `outer` is around `inner`, each with its place in the order: an empty one is
/// around none, and an empty one at another's edge is outside it.
fn holds(
    (outer_at, outer): (usize, &Range<usize>),
    (inner_at, inner): (usize, &Range<usize>),
) -> bool {
    if outer_at == inner_at || outer.is_empty() {
        return false;
    }
    if inner.is_empty() {
        return outer.start < inner.start && inner.end < outer.end;
    }
    let covers = outer.start <= inner.start && inner.end <= outer.end;
    covers && (outer != inner || outer_at < inner_at)
}

/// Edits, sorted, apart and in the offsets before them, with what those before each add to an offset.
pub(super) struct Moves<'a> {
    edits: &'a [OffsetEdit],
    /// How far the edits before each one move what is after them, and at the end all of them.
    shifts: Vec<isize>,
}

impl<'a> Moves<'a> {
    pub(super) fn new(edits: &'a [OffsetEdit]) -> Self {
        let mut shift = 0isize;
        let mut shifts = Vec::with_capacity(edits.len() + 1);
        shifts.push(0);
        for edit in edits {
            shift += edit.new_len.cast_signed() - edit.old_len.cast_signed();
            shifts.push(shift);
        }
        Self { edits, shifts }
    }

    /// The first edit that ends past `offset`.
    fn ends_past(&self, offset: usize) -> Option<&OffsetEdit> {
        let index = (self.edits).partition_point(|edit| edit.start + edit.old_len <= offset);
        self.edits.get(index)
    }

    /// Whether an edit takes text on both sides of `offset`.
    fn cuts_at(&self, offset: usize) -> bool {
        (self.ends_past(offset)).is_some_and(|edit| edit.start < offset && edit.old_len > 0)
    }

    /// Whether an edit takes text on both sides of an end of `range`.
    fn cuts(&self, range: &Range<usize>) -> bool {
        self.cuts_at(range.start) || self.cuts_at(range.end)
    }

    /// Whether an edit takes all of `range`, or what is on both sides of an empty one.
    fn takes(&self, range: &Range<usize>) -> bool {
        if range.is_empty() {
            return self.cuts_at(range.start);
        }
        (self.ends_past(range.start))
            .is_some_and(|edit| edit.start <= range.start && range.end <= edit.start + edit.old_len)
    }

    /// Whether an edit is in `range` or at an end of it.
    fn touches(&self, range: &Range<usize>) -> bool {
        let index = (self.edits).partition_point(|edit| edit.start + edit.old_len < range.start);
        (self.edits.get(index)).is_some_and(|edit| edit.start <= range.end)
    }

    /// `offset`, which no edit cuts, after the edits. Text that takes the place of other text up to
    /// `offset` goes before it, and from `offset` on, after it. The `bias` is for text put in at
    /// it: [`Bias::Left`] leaves `offset` before that.
    fn of(&self, offset: usize, bias: Bias) -> usize {
        let mut index = (self.edits).partition_point(|edit| edit.start + edit.old_len < offset);
        while let Some(edit) = self.edits.get(index) {
            let before = if edit.old_len == 0 {
                edit.start == offset && bias == Bias::Right
            } else {
                edit.start + edit.old_len == offset
            };
            if !before {
                break;
            }
            index += 1;
        }
        offset.saturating_add_signed(self.shifts[index])
    }
}

#[cfg(test)]
mod tests;
