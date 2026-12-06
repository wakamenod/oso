//! Runs of hidden text and display lines over a [`FoldMap`] (ADR 0229, 1): the run a
//! placeholder stands for, and display lines to and from offsets.
//!
//! Must not depend on: `selection`, `buffer`, `window` or other editor state.

#[cfg(test)]
use super::Folds;
use super::{Bytes, Fold, FoldItem, FoldMap, FoldSummary, Shown, line_of, line_start};
use crate::display_map::tab_map::TabMap;
use crate::sum_tree::Bias;

impl FoldMap {
    /// The run of hidden text that holds or starts at `offset`, folds that touch joined, with
    /// the first one's placeholder; or, if `ending`, the run that holds the byte before
    /// `offset`. O(log f) plus the folds in the run.
    pub(crate) fn run_at(&self, offset: usize, ending: bool) -> Option<Fold<'_>> {
        let mut cursor = self.tree.cursor::<Bytes>();
        let target = if ending {
            offset.checked_sub(1)?
        } else {
            offset
        };
        cursor.seek(&Bytes(target), Bias::Right);
        let Some(FoldItem::Fold(_)) = cursor.item() else {
            return None;
        };
        // Back to the run's first fold.
        while cursor.start().0 > 0 {
            let at = cursor.start().0;
            cursor.prev();
            if !matches!(cursor.item(), Some(FoldItem::Fold(_))) {
                cursor.seek(&Bytes(at), Bias::Right);
                break;
            }
        }
        let start = cursor.start().0;
        let Some(FoldItem::Fold(first)) = cursor.item() else {
            unreachable!("a run starts with a fold")
        };
        let placeholder: &str = &first.placeholder;
        let mut end = start;
        while let Some(FoldItem::Fold(hidden)) = cursor.item() {
            end += hidden.bytes;
            cursor.next();
        }
        Some(Fold {
            range: start..end,
            placeholder,
        })
    }

    /// How many display lines there are, `tab` the buffer's tab map.
    pub(crate) fn line_count(&self, tab: &TabMap) -> usize {
        tab.summary().lines + 1 - self.tree.summary().breaks
    }

    /// The display line that holds `offset`: a fold's text, and what follows it to the next
    /// line break, are on the display line of its start.
    pub(crate) fn line_of(&self, offset: usize, tab: &TabMap) -> usize {
        let mut cursor = self.tree.cursor::<(Bytes, FoldSummary)>();
        cursor.seek(&Bytes(offset), Bias::Right);
        let before = cursor.start().1;
        let at = match cursor.item() {
            Some(FoldItem::Fold(_)) => before.bytes,
            _ => offset,
        };
        line_of(tab, at) - before.breaks
    }

    /// Where display line `line` starts: the start of a buffer line that shows; the last
    /// display line's start past the last. One seek: the line starts after the `line`th line
    /// break that shows, past the ones the folds before it hide. O(log f + log n).
    pub(crate) fn line_start(&self, line: usize, tab: &TabMap) -> usize {
        let line = line.min(self.line_count(tab) - 1);
        let mut cursor = self.tree.cursor::<(Shown, FoldSummary)>();
        // The gap that holds that line break, or the first item for line 0.
        cursor.seek(&Shown(line), Bias::Left);
        line_start(tab, line + cursor.start().1.breaks)
    }

    /// [`FoldMap::line_start`] by a search over the folds, as it was before the gaps counted
    /// their line breaks: the oracle its tests answer to.
    #[cfg(test)]
    pub(crate) fn line_start_by_search(&self, line: usize, tab: &TabMap) -> usize {
        let line = line.min(self.line_count(tab) - 1);
        // The folds that start on a display line before it: what they hide is before it.
        let (mut low, mut high) = (0, self.count());
        while low < high {
            let middle = low + (high - low) / 2;
            let (fold, before) = self.nth(middle);
            if line_of(tab, fold.range.start) - before.breaks < line {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        let breaks = if low == self.count() {
            self.tree.summary().breaks
        } else {
            self.nth(low).1.breaks
        };
        line_start(tab, line + breaks)
    }

    /// Fold `index`, and what the tree holds before it.
    #[cfg(test)]
    fn nth(&self, index: usize) -> (Fold<'_>, FoldSummary) {
        let mut cursor = self.tree.cursor::<(Folds, FoldSummary)>();
        cursor.seek(&Folds(index), Bias::Right);
        let before = cursor.start().1;
        match cursor.item() {
            Some(FoldItem::Fold(hidden)) => (
                Fold {
                    range: before.bytes..before.bytes + hidden.bytes,
                    placeholder: &hidden.placeholder,
                },
                before,
            ),
            _ => unreachable!("fold {index} of {} folds", self.count()),
        }
    }
}
