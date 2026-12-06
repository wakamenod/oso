//! Folds (ADR 0229): ranges of the buffer a window shows as a placeholder, kept in step with
//! each edit as an Emacs overlay that grows at neither end.
//!
//! Must not depend on: `selection`, `buffer`, `window` or other editor state. It reads the
//! [`TabMap`] for lines; it changes no column of the TabMap's.
//!
//! - The [`FoldMap`] is a [`SumTree`] of gaps and the outermost folds that covers the buffer.
//!   Each fold holds the folds inside it as a `FoldMap` of its own, in offsets from its start,
//!   so that they stay folded when it is shown, as Emacs's nested overlays do. Folds touch but
//!   never overlap: one that would cross another takes it in.
//! - A fold hides `start..end`. A line break inside one ends no row: a **display line** is a
//!   buffer line with what the folds that start on it hide, and the rest of the line each
//!   ends on, joined to it. Folds that touch are one run of hidden text, shown as one
//!   placeholder, the first's. Each fold counts the line breaks it hides and each gap those that
//!   show, so a display line and an offset convert in one seek of the tree and one of the
//!   TabMap, O(log f + log n), f the outermost folds.
//!
//! No `Debug` here prints an offset, as where folds are tells where a buffer's headings are.

use std::fmt;
use std::ops::Range;
use std::sync::Arc;

use super::tab_map::{TabMap, TabPoint};
use crate::sum_tree::{Bias, Dimension, Item, SumTree, Summary};

/// The most bytes a placeholder holds.
pub const MAX_PLACEHOLDER_BYTES: usize = 16;

/// A fold, as [`DisplaySnapshot::folds_in`](super::DisplaySnapshot::folds_in) gives it.
#[derive(Clone, PartialEq, Eq)]
pub struct Fold<'a> {
    /// The hidden text.
    pub range: Range<usize>,
    /// What shows at `range.start` in its place.
    pub placeholder: &'a str,
}

impl fmt::Debug for Fold<'_> {
    /// Leaves out the range (see the module docs).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Fold")
            .field("placeholder", &self.placeholder)
            .finish_non_exhaustive()
    }
}

/// Whether `placeholder` may stand for a fold: at most [`MAX_PLACEHOLDER_BYTES`], one row, and
/// no control, bidirectional control or invisible character, which would draw as an escape,
/// reorder the row or show nothing.
pub(crate) fn placeholder_allowed(placeholder: &str) -> bool {
    // Invisible characters take in bidi controls and the line and paragraph separators.
    placeholder.len() <= MAX_PLACEHOLDER_BYTES
        && !placeholder
            .chars()
            .any(|c| c.is_control() || super::cell::is_invisible(c))
}

/// One fold's hidden text.
#[derive(Clone)]
struct Hidden {
    bytes: usize,
    /// The line breaks in it; 0 in a fold inside another, whose lines nothing reads.
    breaks: usize,
    placeholder: Arc<str>,
    /// The folds inside it, in offsets from its start.
    inner: FoldMap,
}

#[derive(Clone)]
enum FoldItem {
    /// Text that shows, never empty, and the line breaks in it; 0 in a fold inside another,
    /// whose lines nothing reads, and before the first fold is made.
    Gap {
        bytes: usize,
        breaks: usize,
    },
    Fold(Hidden),
}

/// What an item, or a subtree, holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct FoldSummary {
    bytes: usize,
    folds: usize,
    /// The line breaks folds hide.
    breaks: usize,
    /// The line breaks in the text that shows: a fold's display line is how many come before
    /// it.
    shown: usize,
}

impl Summary for FoldSummary {
    fn add_summary(&mut self, other: &Self) {
        self.bytes += other.bytes;
        self.folds += other.folds;
        self.breaks += other.breaks;
        self.shown += other.shown;
    }
}

impl Item for FoldItem {
    type Summary = FoldSummary;

    fn summary(&self) -> FoldSummary {
        match self {
            Self::Gap { bytes, breaks } => FoldSummary {
                bytes: *bytes,
                shown: *breaks,
                ..FoldSummary::default()
            },
            Self::Fold(hidden) => FoldSummary {
                bytes: hidden.bytes,
                folds: 1,
                breaks: hidden.breaks,
                shown: 0,
            },
        }
    }
}

impl Dimension<FoldSummary> for FoldSummary {
    fn add_summary(&mut self, summary: &FoldSummary) {
        Summary::add_summary(self, summary);
    }
}

/// A position in bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Bytes(usize);

impl Dimension<FoldSummary> for Bytes {
    fn add_summary(&mut self, summary: &FoldSummary) {
        self.0 += summary.bytes;
    }
}

#[cfg(test)]
/// A position in folds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Folds(usize);

#[cfg(test)]
impl Dimension<FoldSummary> for Folds {
    fn add_summary(&mut self, summary: &FoldSummary) {
        self.0 += summary.folds;
    }
}

/// A position in the line breaks that show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Shown(usize);

impl Dimension<FoldSummary> for Shown {
    fn add_summary(&mut self, summary: &FoldSummary) {
        self.0 += summary.shown;
    }
}

/// A fold with its place, while a stretch of the tree is rebuilt.
#[derive(Clone)]
struct Placed {
    range: Range<usize>,
    placeholder: Arc<str>,
    inner: FoldMap,
}

/// A stretch of the tree taken out to be rebuilt: the folds in it, where it starts and ends.
struct Stretch {
    left: SumTree<FoldItem>,
    start: usize,
    end: usize,
    folds: Vec<Placed>,
    right: SumTree<FoldItem>,
}

/// The folds of one buffer, or those inside one fold. O(1) to clone.
#[derive(Clone)]
pub(crate) struct FoldMap {
    tree: SumTree<FoldItem>,
}

impl fmt::Debug for FoldMap {
    /// Leaves out the folds (see the module docs).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FoldMap")
            .field("folds", &self.count())
            .finish_non_exhaustive()
    }
}

/// The buffer line `offset` is on.
fn line_of(tab: &TabMap, offset: usize) -> usize {
    tab.to_tab_point(offset).row
}

/// Where buffer line `line` starts.
fn line_start(tab: &TabMap, line: usize) -> usize {
    tab.to_offset(TabPoint::new(line, 0), Bias::Left)
}

impl FoldMap {
    /// No folds over a text `len` bytes long.
    pub(crate) fn new(len: usize) -> Self {
        let mut tree = SumTree::new();
        if len > 0 {
            tree.push(FoldItem::Gap {
                bytes: len,
                breaks: 0,
            });
        }
        Self { tree }
    }

    /// `folds`, in order and apart, over a text `len` bytes long, inside another fold.
    fn of(len: usize, folds: Vec<Placed>) -> Self {
        let mut map = Self::new(0);
        map.put(
            Stretch {
                left: SumTree::new(),
                start: 0,
                end: len,
                folds,
                right: SumTree::new(),
            },
            None,
        );
        map
    }

    /// How many outermost folds there are.
    pub(crate) fn count(&self) -> usize {
        self.tree.summary().folds
    }

    /// The length of the text it covers.
    pub(crate) fn len(&self) -> usize {
        self.tree.summary().bytes
    }

    /// The outermost folds, in order, as [`Placed`] ones `base` bytes on.
    fn placed(&self, base: usize) -> Vec<Placed> {
        let mut at = base;
        let mut folds = Vec::new();
        for item in self.tree.iter() {
            let bytes = item.summary().bytes;
            if let FoldItem::Fold(hidden) = item {
                folds.push(Placed {
                    range: at..at + bytes,
                    placeholder: hidden.placeholder.clone(),
                    inner: hidden.inner.clone(),
                });
            }
            at += bytes;
        }
        folds
    }

    /// Hides `range` with `placeholder`, `tab` the buffer's tab map, as Emacs adds an overlay:
    /// the folds inside it stay inside it, and inside a fold it goes inside that one; the range
    /// of a fold gets the new placeholder; a fold it crosses it takes in. Its ends go to the
    /// starts of the display clusters they are in. False, changing nothing, for a range that
    /// hides nothing or a placeholder [`placeholder_allowed`] refuses. O(log f) plus the folds
    /// it takes in, at each level it goes down.
    pub(crate) fn fold(&mut self, range: Range<usize>, placeholder: &str, tab: &TabMap) -> bool {
        let len = self.len();
        let start = tab.cluster_at(range.start.min(len)).0;
        let end = tab.cluster_at(range.end.min(len)).0;
        if start >= end || !placeholder_allowed(placeholder) {
            return false;
        }
        self.fold_in(start..end, placeholder.into(), Some(tab));
        true
    }

    fn fold_in(&mut self, range: Range<usize>, placeholder: Arc<str>, tab: Option<&TabMap>) {
        let mut stretch = self.take(range.start, range.end);
        let holding = stretch
            .folds
            .iter_mut()
            .find(|fold| fold.range.start <= range.start && range.end <= fold.range.end);
        if let Some(fold) = holding {
            if fold.range == range {
                fold.placeholder = placeholder;
            } else {
                let base = fold.range.start;
                fold.inner
                    .fold_in(range.start - base..range.end - base, placeholder, None);
            }
            self.put(stretch, tab);
            return;
        }
        // The folds it crosses join it; then those that cross the union, and so on.
        let mut union = range;
        loop {
            let before = union.clone();
            for fold in &stretch.folds {
                if fold.range.start < union.end && fold.range.end > union.start {
                    union = union.start.min(fold.range.start)..union.end.max(fold.range.end);
                }
            }
            if union == before {
                break;
            }
        }
        let (inside, mut folds): (Vec<Placed>, Vec<Placed>) = stretch
            .folds
            .into_iter()
            .partition(|fold| fold.range.start < union.end && fold.range.end > union.start);
        let inner = Self::of(
            union.len(),
            inside
                .into_iter()
                .map(|fold| Placed {
                    range: fold.range.start - union.start..fold.range.end - union.start,
                    ..fold
                })
                .collect(),
        );
        let at = folds.partition_point(|fold| fold.range.start < union.start);
        folds.insert(
            at,
            Placed {
                range: union,
                placeholder,
                inner,
            },
        );
        stretch.folds = folds;
        self.put(stretch, tab);
    }

    /// Shows the outermost folds that meet `range`, and the folds inside them stay folded; an
    /// empty range meets the fold whose text holds its offset or starts there. Whether it
    /// showed one. O(log f) plus the folds it shows and those that come out of them.
    pub(crate) fn unfold(&mut self, range: Range<usize>, tab: &TabMap) -> bool {
        let end = range.end.max(range.start + 1);
        let mut stretch = self.take(range.start, end);
        let mut shown = false;
        let mut folds = Vec::with_capacity(stretch.folds.len());
        for fold in stretch.folds {
            if fold.range.start < end && fold.range.end > range.start {
                shown = true;
                folds.extend(fold.inner.placed(fold.range.start));
            } else {
                folds.push(fold);
            }
        }
        stretch.folds = folds;
        self.put(stretch, Some(tab));
        shown
    }

    /// Follows an edit that replaced `replaced` with `inserted` bytes as `kind` says, `tab` the
    /// tab map after it. A fold follows as an overlay that grows at neither end: text inserted
    /// inside it is hidden, at either end it shows; a deletion shrinks it, and one of all its
    /// text removes it; a replacement keeps it over the text that replaced its own (ADR 0229,
    /// 4). The folds inside one follow as well. O(log f) plus the folds the edit meets, at each
    /// level it reaches.
    pub(crate) fn edit(
        &mut self,
        replaced: Range<usize>,
        inserted: usize,
        kind: EditKind,
        tab: &TabMap,
    ) {
        let new_len = tab.summary().bytes;
        self.edit_in(replaced, inserted, kind, Some(tab), new_len);
    }

    fn edit_in(
        &mut self,
        replaced: Range<usize>,
        inserted: usize,
        kind: EditKind,
        tab: Option<&TabMap>,
        new_len: usize,
    ) {
        if self.count() == 0 {
            *self = Self::new(new_len);
            return;
        }
        let (a, b) = (replaced.start, replaced.end);
        let mut stretch = self.take(a, b);
        for fold in &mut stretch.folds {
            let (start, end) = (fold.range.start, fold.range.end);
            let range = follow(start..end, a..b, inserted, kind);
            // The edit as the folds inside it see it, in offsets from its start: what it
            // deletes of its text, and what it inserts there, which is inside it when the fold
            // still holds it afterwards.
            if b > start && a < end {
                let (from, to) = (a.max(start) - start, b.min(end) - start);
                let held = range.start <= a && a + inserted <= range.end;
                let put = if held { inserted } else { 0 };
                let len = end - start - (to - from) + put;
                fold.inner.edit_in(from..to, put, kind, None, len);
            }
            fold.range = range;
        }
        stretch.folds.retain(|fold| !fold.range.is_empty());
        // The edit's range lies in the stretch taken for it.
        stretch.end = stretch.end + inserted - (b - a);
        self.put(stretch, tab);
        debug_assert_eq!(self.len(), new_len);
    }

    /// Takes out the stretch of the tree that holds `start..end` and the folds that touch it,
    /// with a gap on either side if one is there, so that what is put back joins no gap to
    /// another.
    fn take(&mut self, start: usize, end: usize) -> Stretch {
        let (mut left, rest) = self.tree.split(&Bytes(start), Bias::Left);
        let mut from = left.summary().bytes;
        let mut middle: Vec<FoldItem> = Vec::new();
        // The last item of `left`, if a gap.
        if from > 0 {
            let (kept, last) = left.split(&Bytes(from - 1), Bias::Right);
            if let Some(gap @ FoldItem::Gap { bytes, .. }) = last.iter().next() {
                from -= bytes;
                middle.push(gap.clone());
                left = kept;
            }
        }
        let skipped = left.summary().bytes
            + middle
                .iter()
                .map(|item| item.summary().bytes)
                .sum::<usize>();
        let (taken, mut right) = rest.split(&Bytes(end.saturating_sub(skipped)), Bias::Right);
        middle.extend(taken.iter().cloned());
        // The item that holds `end` or starts there, and after a fold, the gap after it.
        while let Some(first) = right.iter().next().cloned() {
            let after_fold = matches!(middle.last(), Some(FoldItem::Fold(_)));
            let reached = from
                + middle
                    .iter()
                    .map(|item| item.summary().bytes)
                    .sum::<usize>();
            if reached > end && !(after_fold && matches!(first, FoldItem::Gap { .. })) {
                break;
            }
            right = right.split(&Bytes(first.summary().bytes), Bias::Right).1;
            middle.push(first);
        }
        let mut at = from;
        let mut folds = Vec::new();
        for item in middle {
            let bytes = item.summary().bytes;
            if let FoldItem::Fold(hidden) = item {
                folds.push(Placed {
                    range: at..at + bytes,
                    placeholder: hidden.placeholder,
                    inner: hidden.inner,
                });
            }
            at += bytes;
        }
        Stretch {
            left,
            start: from,
            end: at,
            folds,
            right,
        }
    }

    /// Puts back a stretch with its folds changed, in order and apart, `tab` the tab map now
    /// for the outermost folds and the gaps between them, which count their line breaks. Reads
    /// one line from `tab` at each edge of a fold and of the stretch.
    fn put(&mut self, stretch: Stretch, tab: Option<&TabMap>) {
        let Stretch {
            mut left,
            start,
            end,
            folds,
            right,
        } = stretch;
        let line = |offset| tab.map_or(0, |tab| line_of(tab, offset));
        let (mut at, mut at_line) = (start, line(start));
        for fold in folds {
            debug_assert!(at <= fold.range.start && fold.range.end <= end);
            debug_assert_eq!(fold.inner.len(), fold.range.len());
            let start_line = line(fold.range.start);
            if fold.range.start > at {
                left.push(FoldItem::Gap {
                    bytes: fold.range.start - at,
                    breaks: start_line - at_line,
                });
            }
            let end_line = line(fold.range.end);
            left.push(FoldItem::Fold(Hidden {
                bytes: fold.range.len(),
                breaks: end_line - start_line,
                placeholder: fold.placeholder,
                inner: fold.inner,
            }));
            (at, at_line) = (fold.range.end, end_line);
        }
        if end > at {
            left.push(FoldItem::Gap {
                bytes: end - at,
                breaks: line(end) - at_line,
            });
        }
        left.append(right);
        self.tree = left;
        if let Some(tab) = tab {
            let summary = self.tree.summary();
            debug_assert_eq!(summary.breaks + summary.shown, tab.summary().lines);
        }
    }

    /// The outermost folds that meet `range`, in order; an empty range meets the fold whose
    /// text holds its offset. O(log f) plus the folds it gives.
    pub(crate) fn folds_in(&self, range: Range<usize>) -> impl Iterator<Item = Fold<'_>> + '_ {
        let mut cursor = self.tree.cursor::<Bytes>();
        cursor.seek(&Bytes(range.start), Bias::Right);
        // A fold that ends at `range.start` does not meet it; one that holds it does.
        let end = range.end.max(range.start + 1);
        std::iter::from_fn(move || {
            loop {
                let start = cursor.start().0;
                if start >= end {
                    return None;
                }
                let item = cursor.item()?;
                cursor.next();
                if let FoldItem::Fold(hidden) = item {
                    return Some(Fold {
                        range: start..start + hidden.bytes,
                        placeholder: &hidden.placeholder,
                    });
                }
            }
        })
    }

    /// The folds inside the outermost fold whose text holds `offset`, and that fold's start.
    #[cfg(test)]
    pub(crate) fn inner_at(&self, offset: usize) -> Option<(&FoldMap, usize)> {
        let mut cursor = self.tree.cursor::<Bytes>();
        cursor.seek(&Bytes(offset), Bias::Right);
        match cursor.item()? {
            FoldItem::Fold(hidden) => Some((&hidden.inner, cursor.start().0)),
            FoldItem::Gap { .. } => None,
        }
    }

    /// Whether the character at `offset` is hidden.
    pub(crate) fn is_folded(&self, offset: usize) -> bool {
        let mut cursor = self.tree.cursor::<Bytes>();
        cursor.seek(&Bytes(offset), Bias::Right);
        matches!(cursor.item(), Some(FoldItem::Fold(_)))
    }
}

/// What an edit did to the text it changed, for the folds to follow it as Emacs's overlays
/// follow its primitive (ADR 0229, 4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EditKind {
    /// A deletion and then an insertion, as typing over a region and an undo make them.
    Spliced,
    /// A replacement, as Emacs's `replace-match` makes it for query-replace.
    Replaced,
}

/// Where `range`, a fold's text, goes after an edit replaced `replaced` with `inserted`
/// bytes as `kind` says. Spliced, deleted text takes the positions in it to its start, and
/// inserted text goes after a fold's start at its offset and before its end at its offset, as
/// an Emacs overlay that grows at neither end. Replaced, as Emacs's `replace-match` moves
/// them (`adjust_markers_for_replace`, Emacs 32): a position inside the replaced text goes
/// to its start, and one at its end or past it shifts, so a fold keeps the text that replaced
/// its own; a replacement of nothing is an insertion. An empty range is a fold whose text is
/// all gone.
pub(super) fn follow(
    range: Range<usize>,
    replaced: Range<usize>,
    inserted: usize,
    kind: EditKind,
) -> Range<usize> {
    let (a, b) = (replaced.start, replaced.end);
    if kind == EditKind::Replaced && b > a {
        let moved = |x: usize| {
            if x >= b {
                x - (b - a) + inserted
            } else if x > a {
                a
            } else {
                x
            }
        };
        let (start, end) = (moved(range.start), moved(range.end));
        return start..end.max(start);
    }
    let deleted = |x: usize| {
        if x <= a {
            x
        } else if x < b {
            a
        } else {
            x - (b - a)
        }
    };
    let (start, end) = (deleted(range.start), deleted(range.end));
    let start = if start >= a { start + inserted } else { start };
    let end = if end > a { end + inserted } else { end };
    start..end.max(start)
}

#[cfg(test)]
mod edit_tests;
mod lines;
mod refold;
#[cfg(test)]
mod tests;
