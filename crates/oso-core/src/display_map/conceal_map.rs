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
        // Two that a deletion brings together are one.
        stretch.conceals = join(
            stretch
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
                .collect(),
        );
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
        let mut reached = from
            + middle
                .iter()
                .map(|item| item.summary().bytes)
                .sum::<usize>();
        // Every item that starts at or before `end`, and after a conceal, the gap after it:
        // read in order, and cut from the rest in one split.
        let mut taken = 0;
        for first in rest.iter() {
            let after_conceal = matches!(middle.last(), Some(ConcealItem::Hidden(_)));
            if reached > end && !(after_conceal && matches!(first, ConcealItem::Gap(_))) {
                break;
            }
            let bytes = first.summary().bytes;
            reached += bytes;
            taken += bytes;
            middle.push(first.clone());
        }
        let right = rest.split(&Bytes(taken), Bias::Right).1;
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

    /// Puts back a stretch with its conceals changed, in order and apart, as one tree.
    fn put(&mut self, stretch: Stretch) {
        let Stretch {
            mut left,
            start,
            end,
            conceals,
            right,
        } = stretch;
        let mut at = start;
        let mut items = Vec::with_capacity(conceals.len() * 2 + 1);
        for conceal in conceals {
            debug_assert!(at <= conceal.start && conceal.end <= end && !conceal.is_empty());
            if conceal.start > at {
                items.push(ConcealItem::Gap(conceal.start - at));
            }
            items.push(ConcealItem::Hidden(conceal.len()));
            at = conceal.end;
        }
        if end > at {
            items.push(ConcealItem::Gap(end - at));
        }
        left.append(items.into_iter().collect());
        left.append(right);
        self.tree = left;
    }
}

/// The most ranges a [`ConcealWatch`] keeps apart: past them, one range over them all.
const MOST_DIRT: usize = 64;

/// What changed of a buffer's text since the mode that conceals its markup last read it, and
/// where the lines it shows as typed for the cursors are, both following the edits since
/// (ADR 0244, 3). Not in a snapshot.
#[derive(Clone, Default)]
pub(crate) struct ConcealWatch {
    /// Whether a mode conceals the buffer's markup.
    pub(crate) on: bool,
    /// The ranges of text edits made or changed since it was read, in order and apart.
    dirt: Vec<Range<usize>>,
    /// An offset on each line shown as typed.
    shown: Vec<usize>,
}

impl fmt::Debug for ConcealWatch {
    /// Leaves out the offsets (see the module docs).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConcealWatch")
            .field("on", &self.on)
            .field("dirt", &self.dirt.len())
            .field("shown", &self.shown.len())
            .finish()
    }
}

impl ConcealWatch {
    /// A watch with nothing to read again, on if `on`.
    pub(crate) fn new(on: bool) -> Self {
        Self {
            on,
            ..Self::default()
        }
    }

    /// Follows an edit that replaced `replaced` with `inserted` bytes: what it made is dirt,
    /// and the rest moves with the text.
    pub(crate) fn edit(&mut self, replaced: &Range<usize>, inserted: usize) {
        if !self.on {
            return;
        }
        let (a, b, made) = (replaced.start, replaced.end, replaced.start + inserted);
        let after = |at: usize| at + inserted - (b - a);
        let start = |at: usize| match at {
            _ if at <= a => at,
            _ if at >= b => after(at),
            _ => a,
        };
        let end = |at: usize| match at {
            _ if at <= a => at,
            _ if at >= b => after(at),
            _ => made,
        };
        for range in &mut self.dirt {
            *range = start(range.start)..end(range.end);
        }
        for at in &mut self.shown {
            *at = start(*at);
        }
        self.dirty(a..made);
    }

    /// Adds `range` to the dirt.
    pub(crate) fn dirty(&mut self, range: Range<usize>) {
        if !self.on {
            return;
        }
        self.dirt.push(range);
        self.dirt.sort_by_key(|range| range.start);
        self.dirt = join(std::mem::take(&mut self.dirt));
        if self.dirt.len() > MOST_DIRT {
            let start = self.dirt[0].start;
            let end = self
                .dirt
                .iter()
                .map(|range| range.end)
                .max()
                .unwrap_or(start);
            self.dirt.clear();
            self.dirt.push(start..end);
        }
    }

    /// Takes the dirt and the lines shown as typed: what to read again.
    pub(crate) fn take(&mut self) -> (Vec<Range<usize>>, Vec<usize>) {
        (
            std::mem::take(&mut self.dirt),
            std::mem::take(&mut self.shown),
        )
    }

    /// Adds `starts`, offsets on lines shown as typed.
    pub(crate) fn add_shown(&mut self, starts: &[usize]) {
        self.shown.extend_from_slice(starts);
    }

    /// Sets an offset on each line now shown as typed.
    pub(crate) fn set_shown(&mut self, shown: Vec<usize>) {
        self.shown = shown;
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
