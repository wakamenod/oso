//! Folding a stretch again in one batch (ADR 0229; ADR 0228, step 10): the folds inside it
//! that the caller does not keep go, and new ones come in, as Org's visibility commands change
//! their outline folds over a subtree or the whole buffer and leave its drawers' and blocks'.
//!
//! Must not depend on: `selection`, `buffer`, `window` or other editor state.
//!
//! - One take and one put of the tree, however many folds change: an Org buffer's `S-TAB`
//!   changes one fold for each heading, and a fold at a time costs a take and a put each.
//! - The folds are flattened, every nested one too, then nested again from their ranges in
//!   one pass with a stack, so no recursion goes as deep as the folds nest.
//! - The result is what putting the new folds in one after another with [`FoldMap::fold`]
//!   gives. A new fold that crosses another, which Org's never do, is put in that way.

use std::ops::Range;
use std::sync::Arc;

use super::{FoldMap, Placed, placeholder_allowed};
use crate::display_map::tab_map::TabMap;

/// A fold with its place and those inside it, while the stretch is nested again.
struct Open {
    range: Range<usize>,
    placeholder: Arc<str>,
    inner: Vec<Placed>,
}

impl FoldMap {
    /// Every fold's range, nested ones too, an outer one before those inside it, as Org's
    /// commands read them before they fold again. O(f).
    pub(crate) fn every(&self) -> Vec<Range<usize>> {
        flatten(self.placed(0))
            .into_iter()
            .map(|(range, _)| range)
            .collect()
    }

    /// Folds `range` again: every fold inside it, at any depth, goes unless `keep` keeps it,
    /// and `folds`, clipped to `range`, come in behind `placeholder`, `tab` the buffer's tab
    /// map. A fold that reaches past `range` stays, with what it holds outside `range`. The
    /// folds that stay and those that come nest by their ranges, the ends of the new ones at
    /// the starts of the display clusters they are in, as [`FoldMap::fold`] would put them in
    /// one after another: a new one with the range of one there gives it its placeholder, and
    /// one that crosses another joins it. Whether a fold went or came. False, changing nothing, for
    /// a placeholder [`placeholder_allowed`] refuses while `folds` hide something. O(f log f)
    /// in the folds the stretch holds and those that come.
    pub(crate) fn refold(
        &mut self,
        range: Range<usize>,
        keep: &dyn Fn(&Range<usize>) -> bool,
        folds: &[Range<usize>],
        placeholder: &str,
        tab: &TabMap,
    ) -> bool {
        let len = self.len();
        let range = range.start.min(len)..range.end.min(len);
        let added: Vec<Range<usize>> = folds
            .iter()
            .map(|fold| {
                let start = tab.cluster_at(fold.start.max(range.start).min(range.end)).0;
                let end = tab.cluster_at(fold.end.min(range.end)).0;
                start..end
            })
            .filter(|fold| fold.start < fold.end)
            .collect();
        if !added.is_empty() && !placeholder_allowed(placeholder) {
            return false;
        }
        if range.is_empty() && added.is_empty() {
            return false;
        }
        let mut stretch = self.take(range.start, range.end.max(range.start + 1));
        let mut changed = !added.is_empty();
        let mut kept = Vec::new();
        for (range_of, placeholder_of) in flatten(std::mem::take(&mut stretch.folds)) {
            let inside = range.start <= range_of.start && range_of.end <= range.end;
            if inside && !keep(&range_of) {
                changed = true;
            } else {
                kept.push(Entry {
                    range: range_of,
                    placeholder: placeholder_of,
                    new: false,
                });
            }
        }
        let placeholder: Arc<str> = placeholder.into();
        let mut all = kept.clone();
        all.extend(added.iter().map(|fold| Entry {
            range: fold.clone(),
            placeholder: placeholder.clone(),
            new: true,
        }));
        if let Some(folds) = nest(all) {
            stretch.folds = folds;
            self.put(stretch, Some(tab));
        } else {
            // A new fold crosses another: they go in one after another, as `fold` puts
            // them, which joins them. Org's folds never cross, so this is rare.
            stretch.folds = nest(kept).unwrap_or_default();
            self.put(stretch, Some(tab));
            for fold in added {
                self.fold_in(fold, placeholder.clone(), Some(tab));
            }
        }
        changed
    }
}

/// A fold while the stretch is nested again: whether it is one of those that come.
#[derive(Clone)]
struct Entry {
    range: Range<usize>,
    placeholder: Arc<str>,
    new: bool,
}

/// Every fold in `folds` and inside them, with its place in the buffer, outer ones first.
fn flatten(folds: Vec<Placed>) -> Vec<(Range<usize>, Arc<str>)> {
    let mut out = Vec::new();
    let mut pending = folds;
    while let Some(fold) = pending.pop() {
        pending.extend(fold.inner.placed(fold.range.start));
        out.push((fold.range, fold.placeholder));
    }
    out
}

/// `folds` nested by their ranges, the outermost in order, or `None` if one crosses another.
/// A new fold with the range of one before it gives that one its placeholder, as `fold`
/// does; two that were there with one range stay, one inside the other.
fn nest(mut folds: Vec<Entry>) -> Option<Vec<Placed>> {
    // Stable, so those that were there come before new ones with the same range, and an
    // outer one before an inner one with its range.
    folds.sort_by(|a, b| {
        (a.range.start.cmp(&b.range.start))
            .then(b.range.end.cmp(&a.range.end))
            .then(a.new.cmp(&b.new))
    });
    let mut outer: Vec<Placed> = Vec::new();
    let mut stack: Vec<Open> = Vec::new();
    for entry in folds {
        while stack
            .last()
            .is_some_and(|top| top.range.end <= entry.range.start)
        {
            close(&mut stack, &mut outer);
        }
        if let Some(top) = stack.last_mut() {
            if top.range.end < entry.range.end {
                return None;
            }
            if entry.new && top.range == entry.range {
                top.placeholder = entry.placeholder;
                continue;
            }
        }
        stack.push(Open {
            range: entry.range,
            placeholder: entry.placeholder,
            inner: Vec::new(),
        });
    }
    while !stack.is_empty() {
        close(&mut stack, &mut outer);
    }
    Some(outer)
}

/// Ends the innermost open fold: its folds go inside it, in offsets from its start, and it
/// goes inside the one around it, or among the outermost.
fn close(stack: &mut Vec<Open>, outer: &mut Vec<Placed>) {
    let Some(open) = stack.pop() else {
        return;
    };
    let base = open.range.start;
    let inner = FoldMap::of(
        open.range.len(),
        open.inner
            .into_iter()
            .map(|fold| Placed {
                range: fold.range.start - base..fold.range.end - base,
                ..fold
            })
            .collect(),
    );
    let placed = Placed {
        range: open.range,
        placeholder: open.placeholder,
        inner,
    };
    match stack.last_mut() {
        Some(parent) => parent.inner.push(placed),
        None => outer.push(placed),
    }
}

#[cfg(test)]
mod tests;
