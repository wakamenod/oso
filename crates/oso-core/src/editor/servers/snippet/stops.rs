//! A snippet's stops as ranges of a buffer that follow its edits (ADR 0379).
//!
//! Must not depend on: `Editor`, `command` or `keymap`; it works on offsets alone.
//!
//! - Text put in at the edge of the stop the cursor is at goes in that stop, and in those around it
//!   that end there too.
//!   At the edge of any other it stays outside, so that an argument typed is not in the next one.
//! - An edit that takes a stop whole, but not the current one, drops it. One that takes a part of
//!   a stop with text outside it ends the snippet, as where the stops are is then a guess.
//! - An edit costs a search for each stop, of which there are at most [`MAX_STOPS`], and one pass
//!   over the edits.

use std::ops::Range;

use crate::selection::OffsetEdit;
use crate::sum_tree::Bias;

/// The most stops kept, the last one with them: more than a server's snippet is read with.
pub(super) const MAX_STOPS: usize = 128;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Stop {
    range: Range<usize>,
    /// Its place among the stops in the text's order.
    rank: usize,
    /// The stops around it, a bit for each.
    around: u128,
    /// An edit took it.
    gone: bool,
}

/// The stops of one snippet in a buffer, and the one the cursor is at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Stops {
    whole: Range<usize>,
    /// In the order the cursor goes to them. The last is where the snippet ends.
    stops: Vec<Stop>,
    at: usize,
}

/// Where [`Stops::next`] leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Next {
    /// To this stop, with others or its own text to go on from.
    Stop(Range<usize>),
    /// Here, where the snippet ends.
    End(usize),
}

impl Stops {
    /// `stops`, ranges in a snippet's text, once that text covers `whole`, with the first of them
    /// the current one. `None` with none, too many, or one outside the text.
    pub(super) fn new(whole: Range<usize>, stops: &[Range<usize>]) -> Option<Self> {
        let inside = |stop: &Range<usize>| stop.start <= stop.end && stop.end <= whole.len();
        if stops.is_empty() || stops.len() > MAX_STOPS || !stops.iter().all(inside) {
            return None;
        }
        let mut order: Vec<usize> = (0..stops.len()).collect();
        order.sort_by_key(|&index| (stops[index].start, stops[index].end, index));
        let mut ranks = vec![0; stops.len()];
        for (rank, index) in order.into_iter().enumerate() {
            ranks[index] = rank;
        }
        let kept = (stops.iter().enumerate())
            .map(|(index, stop)| Stop {
                range: whole.start + stop.start..whole.start + stop.end,
                rank: ranks[index],
                around: (stops.iter().enumerate())
                    .filter(|&(outer, range)| holds((outer, range), (index, stop)))
                    .fold(0, |around, (outer, _)| around | 1 << outer),
                gone: false,
            })
            .collect();
        Some(Self {
            whole,
            stops: kept,
            at: 0,
        })
    }

    /// The stop the cursor is at.
    pub(super) fn current(&self) -> Range<usize> {
        self.stops[self.at].range.clone()
    }

    /// Where the snippet's text starts.
    pub(super) fn start(&self) -> usize {
        self.whole.start
    }

    /// The blanks put in before the current stop, an empty one, are not in it.
    pub(super) fn leave_blanks(&mut self) {
        let current = &mut self.stops[self.at].range;
        current.start = current.end;
    }

    /// Whether the last stop is the current one.
    pub(super) fn at_last(&self) -> bool {
        self.at + 1 == self.stops.len()
    }

    /// Whether a cursor at `offset` is still in the snippet: past its last character only while the
    /// current stop goes on there.
    pub(super) fn holds(&self, offset: usize) -> bool {
        self.whole.start <= offset && (offset < self.whole.end || offset <= self.current().end)
    }

    /// The stops not yet reached, as they are in the text, each a part of its own: one with text
    /// that the current one or one before it has too is left out, as its frame would cross theirs,
    /// and so is an empty end after all of the text, which is no place to type in (ADR 0379).
    pub(super) fn ahead(&self) -> Vec<Range<usize>> {
        let current = self.current();
        let last = self.stops.len() - 1;
        let mut ahead: Vec<Range<usize>> = (self.stops.iter().enumerate())
            .skip(self.at + 1)
            .filter(|(_, stop)| !stop.gone)
            .map(|(index, stop)| (index, stop.range.clone()))
            .filter(|(index, stop)| *index != last || *stop != (self.whole.end..self.whole.end))
            .map(|(_, stop)| stop)
            .filter(|stop| stop.end <= current.start || current.end <= stop.start)
            .collect();
        ahead.sort_by_key(|stop| (stop.start, stop.end));
        let mut end = 0;
        ahead.retain(|stop| {
            let apart = stop.start >= end;
            if apart {
                end = stop.end;
            }
            apart
        });
        ahead
    }

    /// Goes to the next stop, or to where the snippet ends.
    pub(super) fn next(&mut self) -> Next {
        if self.at_last() {
            return Next::End(self.current().end);
        }
        let last = self.stops.len() - 1;
        self.at = (self.at + 1..last)
            .find(|&index| !self.stops[index].gone)
            .unwrap_or(last);
        let stop = &self.stops[self.at];
        if self.at < last {
            Next::Stop(stop.range.clone())
        } else if stop.gone {
            Next::End(self.whole.end)
        } else if stop.range.is_empty() {
            Next::End(stop.range.end)
        } else {
            Next::Stop(stop.range.clone())
        }
    }

    /// Goes to the stop before, or stays at the first.
    pub(super) fn previous(&mut self) -> Range<usize> {
        self.at = (0..self.at)
            .rfind(|&index| !self.stops[index].gone)
            .unwrap_or(self.at);
        self.current()
    }

    /// Moves the stops through `edits`, sorted, apart and in the offsets before them. Says
    /// whether one touched the current stop, or `None` if the snippet ends.
    pub(super) fn follow(&mut self, edits: &[OffsetEdit]) -> Option<bool> {
        let moves = Moves::new(edits);
        let current = self.stops[self.at].clone();
        if moves.cuts(&self.whole) {
            return None;
        }
        for (index, stop) in self.stops.iter_mut().enumerate() {
            let grows = index == self.at || current.around >> index & 1 == 1;
            if stop.gone {
                continue;
            }
            if !grows && moves.takes(&stop.range) {
                stop.gone = true;
                continue;
            }
            if moves.cuts(&stop.range) {
                return None;
            }
            let (start, end) = if grows {
                at_edges(&stop.range, &current.range)
            } else if !stop.range.is_empty() {
                (Bias::Right, Bias::Left)
            } else if stop.rank > current.rank && stop.range.start == current.range.end {
                // What is typed in the current stop goes before an empty one just after it.
                (Bias::Right, Bias::Right)
            } else {
                (Bias::Left, Bias::Left)
            };
            stop.range = moves.of(stop.range.start, start)..moves.of(stop.range.end, end);
        }
        let (start, end) = at_edges(&self.whole, &current.range);
        let whole = moves.of(self.whole.start, start)..moves.of(self.whole.end, end);
        // An empty stop at an end of the whole is not left outside by text put in there.
        for stop in self.stops.iter_mut().filter(|stop| !stop.gone) {
            stop.range.start = stop.range.start.clamp(whole.start, whole.end);
            stop.range.end = stop.range.end.clamp(whole.start, whole.end);
        }
        self.whole = whole;
        Some(moves.touches(&current.range))
    }
}

/// How the ends of `range`, the current stop's or one around it, take text put in at them: in `range`
/// only where the current stop reaches that end too.
fn at_edges(range: &Range<usize>, current: &Range<usize>) -> (Bias, Bias) {
    let start = if range.start == current.start {
        Bias::Left
    } else {
        Bias::Right
    };
    let end = if range.end == current.end {
        Bias::Right
    } else {
        Bias::Left
    };
    (start, end)
}

/// Whether the stop `outer` is around `inner`, each with its place in the order: an empty one is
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

/// Edits, with what those before each add to an offset.
struct Moves<'a> {
    edits: &'a [OffsetEdit],
    /// How far the edits before each one move what is after them, and at the end all of them.
    shifts: Vec<isize>,
}

impl<'a> Moves<'a> {
    fn new(edits: &'a [OffsetEdit]) -> Self {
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
