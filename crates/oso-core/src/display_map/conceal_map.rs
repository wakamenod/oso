//! Conceals (ADR 0244): ranges inside buffer lines that show nothing, as Org hides its markup.
//! The fold layer reads them beside the folds ([`super::folded`]): a conceal is a run of
//! hidden text with no placeholder.
//!
//! Must not depend on: `selection`, `buffer`, `window` or other editor state. It reads the
//! [`TabMap`] for lines and clusters.
//!
//! - The [`ConcealMap`] is a [`SumTree`] of gaps and conceals that covers the buffer, no two
//!   gaps side by side. Conceals are apart: ones that touch are one.
//! - A conceal never holds a line break, and its ends are on clusters' starts.
//! - Conceals are derived from the text, not the person's: the mode sets a stretch's anew,
//!   and an edit drops those whose text it changes, which the mode sets again. Text inserted
//!   at a conceal's edge shows, so what an edit changes is only inside its range, which the
//!   windows wrap again.
//!
//! No `Debug` here prints an offset, as where markup is tells what the text holds.

use std::fmt;
use std::ops::Range;

use super::tab_map::TabMap;
use crate::sum_tree::{Bias, Dimension, Item, SumTree, Summary};

#[derive(Clone)]
enum ConcealItem {
    /// Text that shows, never empty.
    Gap(usize),
    /// Text that is concealed, never empty.
    Hidden(usize),
}

/// What an item, or a subtree, holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct ConcealSummary {
    bytes: usize,
    conceals: usize,
}

impl Summary for ConcealSummary {
    fn add_summary(&mut self, other: &Self) {
        self.bytes += other.bytes;
        self.conceals += other.conceals;
    }
}

impl Item for ConcealItem {
    type Summary = ConcealSummary;

    fn summary(&self) -> ConcealSummary {
        match *self {
            Self::Gap(bytes) => ConcealSummary { bytes, conceals: 0 },
            Self::Hidden(bytes) => ConcealSummary { bytes, conceals: 1 },
        }
    }
}

/// A position in bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Bytes(usize);

impl Dimension<ConcealSummary> for Bytes {
    fn add_summary(&mut self, summary: &ConcealSummary) {
        self.0 += summary.bytes;
    }
}

/// A stretch of the tree taken out to be rebuilt: the conceals in it, where it starts and
/// ends.
struct Stretch {
    left: SumTree<ConcealItem>,
    start: usize,
    end: usize,
    conceals: Vec<Range<usize>>,
    right: SumTree<ConcealItem>,
}

/// The conceals of one buffer. O(1) to clone.
#[derive(Clone)]
pub(crate) struct ConcealMap {
    tree: SumTree<ConcealItem>,
}

impl fmt::Debug for ConcealMap {
    /// Leaves out the conceals (see the module docs).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConcealMap")
            .field("conceals", &self.count())
            .finish_non_exhaustive()
    }
}

impl ConcealMap {
    /// No conceals over a text `len` bytes long.
    pub(crate) fn new(len: usize) -> Self {
        let mut tree = SumTree::new();
        if len > 0 {
            tree.push(ConcealItem::Gap(len));
        }
        Self { tree }
    }

    /// How many conceals there are.
    pub(crate) fn count(&self) -> usize {
        self.tree.summary().conceals
    }

    /// The length of the text it covers.
    pub(crate) fn len(&self) -> usize {
        self.tree.summary().bytes
    }

    /// Conceals `hidden` in `range` instead of what was concealed there, `tab` the buffer's tab
    /// map: a conceal that reaches outside `range` goes too. Each of `hidden` is clipped to
    /// `range`, its ends taken to the starts of the clusters they are in, and left out if it
    /// then conceals nothing or holds a line break. Whether what is concealed changed.
    /// O(log c) plus the conceals `range` meets and `hidden`.
    pub(crate) fn set(
        &mut self,
        range: Range<usize>,
        hidden: &[Range<usize>],
        tab: &TabMap,
    ) -> bool {
        let len = self.len();
        let range = range.start.min(len)..range.end.min(len);
        let mut new: Vec<Range<usize>> = hidden
            .iter()
            .filter_map(|conceal| {
                let start = tab
                    .cluster_at(conceal.start.clamp(range.start, range.end))
                    .0;
                let end = tab.cluster_at(conceal.end.clamp(range.start, range.end)).0;
                let one_line =
                    start < end && tab.to_tab_point(start).row == tab.to_tab_point(end).row;
                one_line.then_some(start..end)
            })
            .collect();
        if new.is_empty() && self.count() == 0 {
            return false;
        }
        let mut stretch = self.take(range.start, range.end);
        let (met, kept): (Vec<_>, Vec<_>) = stretch
            .conceals
            .into_iter()
            .partition(|conceal| conceal.start < range.end && conceal.end > range.start);
        new.sort_by_key(|conceal| conceal.start);
        let new = join(new);
        let changed = met != new;
        let mut conceals = kept;
        conceals.extend(new);
        conceals.sort_by_key(|conceal| conceal.start);
        stretch.conceals = join(conceals);
        self.put(stretch);
        changed
    }

    /// Follows an edit that replaced `replaced` with `inserted` bytes, making the text
    /// `new_len` long: a conceal whose text it deletes or inserts inside goes, as what it hid
    /// changed; one that ends where the edit starts stays, and one that starts where it ends,
    /// or after, moves. O(log c) plus the conceals it meets.
    pub(crate) fn edit(&mut self, replaced: Range<usize>, inserted: usize, new_len: usize) {
        if self.count() == 0 {
            *self = Self::new(new_len);
            return;
        }
        let (a, b) = (replaced.start, replaced.end);
        let mut stretch = self.take(a, b);
        stretch.conceals = stretch
            .conceals
            .into_iter()
            .filter(|conceal| conceal.end <= a || conceal.start >= b)
            .map(|conceal| {
                if conceal.start >= b {
                    conceal.start + inserted - (b - a)..conceal.end + inserted - (b - a)
                } else {
                    conceal
                }
            })
            .collect();
        stretch.end = stretch.end + inserted - (b - a);
        self.put(stretch);
        debug_assert_eq!(self.len(), new_len);
    }

    /// The first conceal that ends after `at`, in order from there on. O(log c) for the first.
    pub(crate) fn from(&self, at: usize) -> impl Iterator<Item = Range<usize>> + '_ {
        let mut cursor = self.tree.cursor::<Bytes>();
        cursor.seek(&Bytes(at), Bias::Right);
        std::iter::from_fn(move || {
            loop {
                let start = cursor.start().0;
                let item = cursor.item()?;
                cursor.next();
                if let ConcealItem::Hidden(bytes) = *item {
                    return Some(start..start + bytes);
                }
            }
        })
    }

    /// Takes out the stretch of the tree that holds `start..end` and the conceals that touch
    /// it, with the gap on either side, so that what is put back sets no gap beside another.
    fn take(&mut self, start: usize, end: usize) -> Stretch {
        let (mut left, rest) = self.tree.split(&Bytes(start), Bias::Left);
        let mut middle: Vec<ConcealItem> = Vec::new();
        // The last item of `left`, if a gap.
        let mut from = left.summary().bytes;
        if from > 0 {
            let (kept, last) = left.split(&Bytes(from - 1), Bias::Right);
            if let Some(gap @ ConcealItem::Gap(bytes)) = last.iter().next() {
                from -= bytes;
                middle.push(gap.clone());
                left = kept;
            }
        }
        let mut right = rest;
        let mut reached = from
            + middle
                .iter()
                .map(|item| item.summary().bytes)
                .sum::<usize>();
        // Every item that starts at or before `end`, and after a conceal, the gap after it.
        while let Some(first) = right.iter().next().cloned() {
            let after_conceal = matches!(middle.last(), Some(ConcealItem::Hidden(_)));
            if reached > end && !(after_conceal && matches!(first, ConcealItem::Gap(_))) {
                break;
            }
            let bytes = first.summary().bytes;
            right = right.split(&Bytes(bytes), Bias::Right).1;
            reached += bytes;
            middle.push(first);
        }
        let mut at = from;
        let mut conceals = Vec::new();
        for item in middle {
            let bytes = item.summary().bytes;
            if let ConcealItem::Hidden(_) = item {
                conceals.push(at..at + bytes);
            }
            at += bytes;
        }
        Stretch {
            left,
            start: from,
            end: at,
            conceals,
            right,
        }
    }

    /// Puts back a stretch with its conceals changed, in order and apart.
    fn put(&mut self, stretch: Stretch) {
        let Stretch {
            mut left,
            start,
            end,
            conceals,
            right,
        } = stretch;
        let mut at = start;
        for conceal in conceals {
            debug_assert!(at <= conceal.start && conceal.end <= end && !conceal.is_empty());
            if conceal.start > at {
                left.push(ConcealItem::Gap(conceal.start - at));
            }
            left.push(ConcealItem::Hidden(conceal.len()));
            at = conceal.end;
        }
        if end > at {
            left.push(ConcealItem::Gap(end - at));
        }
        left.append(right);
        self.tree = left;
    }
}

/// `conceals`, in order of their starts, with those that touch or overlap joined.
fn join(conceals: Vec<Range<usize>>) -> Vec<Range<usize>> {
    let mut joined: Vec<Range<usize>> = Vec::with_capacity(conceals.len());
    for conceal in conceals {
        match joined.last_mut() {
            Some(last) if conceal.start <= last.end => last.end = last.end.max(conceal.end),
            _ => joined.push(conceal),
        }
    }
    joined
}

#[cfg(test)]
mod tests;
