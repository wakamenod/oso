//! What the display map hides (ADR 0229, ADR 0244): the folds, shown as a placeholder, and the
//! conceals, shown as nothing, as the map changes them and a snapshot reads them.
//!
//! Must not depend on: `selection`, `buffer`, `window` or other editor state.

use std::ops::Range;

#[cfg(doc)]
use super::MAX_PLACEHOLDER_BYTES;
use super::conceal_map::ConcealWatch;
use super::{Bias, DisplayMap, DisplaySnapshot, Fold, TabPoint};
use crate::rope::Rope;

impl DisplayMap {
    /// Conceals `hidden` on buffer lines `lines` instead of what they concealed (ADR 0244):
    /// each range is clipped to the lines, its ends taken to clusters' starts, and left out if
    /// it then conceals nothing or holds a line break. Whether what is concealed changed, which
    /// [`DisplaySnapshot::conceal_revision`] counts for the rows a renderer keeps. O(log c)
    /// plus the conceals the lines had and `hidden`, c the conceals.
    pub(crate) fn conceal(&mut self, lines: Range<usize>, hidden: &[Range<usize>]) -> bool {
        let start = self
            .tab_map
            .to_offset(TabPoint::new(lines.start, 0), Bias::Left);
        let end = if lines.end > self.tab_map.summary().lines {
            self.tab_map.summary().bytes
        } else {
            self.tab_map
                .to_offset(TabPoint::new(lines.end, 0), Bias::Left)
        };
        let changed = self.conceals.set(start..end, hidden, &self.tab_map);
        self.conceal_revision += u64::from(changed);
        changed
    }

    /// Watches the edits for a mode that conceals `buffer`'s markup, or no longer
    /// (ADR 0244, 3), and holds where its headings and blocks are while it does. Its conceals
    /// stay: the mode takes them away. O(n) where it starts, which reads every line's first
    /// bytes; else O(1).
    pub(crate) fn watch_conceals(&mut self, buffer: &Rope, on: bool) {
        self.prefixes.watch(buffer, on);
        self.conceal_watch = ConcealWatch::new(on);
    }

    /// Whether a mode conceals the markup ([`DisplayMap::watch_conceals`]).
    pub(crate) fn conceals_watched(&self) -> bool {
        self.conceal_watch.on
    }

    /// What to read again for the conceals: the ranges of text edits made or changed since the
    /// last call, in order and apart, the sections around a block or a heading that came or
    /// went among them; and an offset on each line set shown as typed
    /// ([`DisplayMap::set_shown`]), where those lines now are.
    pub(crate) fn take_conceal_work(&mut self) -> (Vec<Range<usize>>, Vec<usize>) {
        self.conceal_watch.take()
    }

    /// Adds lines shown as typed, by an offset on each, to those noted.
    pub(crate) fn add_shown(&mut self, starts: &[usize]) {
        self.conceal_watch.add_shown(starts);
    }

    /// Notes the lines shown as typed for the cursors, by an offset on each, for the next
    /// [`DisplayMap::take_conceal_work`].
    pub(crate) fn set_shown(&mut self, shown: Vec<usize>) {
        self.conceal_watch.set_shown(shown);
    }

    /// Hides `range`, showing `placeholder` in its place, as Emacs adds an overlay
    /// (ADR 0229): the folds inside it stay folded inside it, inside a fold it goes inside
    /// that one, and the range of a fold gets the new placeholder; a fold it crosses it
    /// takes in. Its ends go to the starts of the display clusters they are in. False,
    /// changing nothing, for a range that hides nothing or a placeholder longer than
    /// [`MAX_PLACEHOLDER_BYTES`] or holding a control or an invisible character. O(log f)
    /// plus the folds it takes in, f the folds.
    pub fn fold(&mut self, range: Range<usize>, placeholder: &str) -> bool {
        let folded = self.folds.fold(range, placeholder, &self.tab_map);
        self.fold_revision += u64::from(folded);
        folded
    }

    /// Folds `range` again in one batch (ADR 0229; ADR 0228, step 10): every fold inside it
    /// goes unless `keep` keeps it, and `folds`, clipped to `range`, come in behind
    /// `placeholder`, nested with those that stay; a fold that reaches past `range` stays.
    /// Whether a fold went or came. False, changing nothing, for a placeholder
    /// [`DisplayMap::fold`] refuses while `folds` hide something. O(f log f) in the folds
    /// `range` meets and those that come.
    pub fn refold(
        &mut self,
        range: Range<usize>,
        keep: &dyn Fn(&Range<usize>) -> bool,
        folds: &[Range<usize>],
        placeholder: &str,
    ) -> bool {
        let changed = self
            .folds
            .refold(range, keep, folds, placeholder, &self.tab_map);
        self.fold_revision += u64::from(changed);
        changed
    }

    /// Shows the outermost folds that meet `range`; the folds inside them stay folded. An
    /// empty range meets the fold that holds its offset or starts there. Whether it showed
    /// one.
    pub fn unfold(&mut self, range: Range<usize>) -> bool {
        let shown = self.folds.unfold(range, &self.tab_map);
        self.fold_revision += u64::from(shown);
        shown
    }
}

impl DisplaySnapshot {
    /// A number that changes whenever the conceals change (ADR 0244), which neither the
    /// buffer's revision nor [`DisplaySnapshot::fold_revision`] counts: a cache of rows reads
    /// its rows again, and shapes those whose text to show changed.
    pub fn conceal_revision(&self) -> u64 {
        self.conceal_revision
    }

    /// Whether the line that starts at `start` is in a block whose lines are its text, src,
    /// example or export, as Org fontifies it (ADR 0240), or a heading that ends one; false
    /// while nothing holds the blocks.
    pub(crate) fn in_protecting_block(&self, start: usize) -> bool {
        self.prefixes.in_protecting_block(start)
    }

    /// The src, example and export blocks Org fontifies that meet `range`, in order, each from
    /// its first line's start to past its last (ADR 0228, step 13); none while nothing holds
    /// the blocks.
    pub(crate) fn protecting_blocks(&self, range: Range<usize>) -> Vec<Range<usize>> {
        self.prefixes.protecting_blocks(range)
    }

    /// The blocks of code that meet `range`, in order, each from its first line's start to past
    /// its last, or to past `range`: Org's ([`DisplaySnapshot::protecting_blocks`]), or a
    /// Markdown buffer's fenced code (ADR 0351). A buffer holds one index at a time.
    pub(crate) fn code_blocks(&self, range: Range<usize>) -> Vec<Range<usize>> {
        let mut blocks = self.protecting_blocks(range.clone());
        blocks.extend(self.markdown.blocks_in(range));
        blocks
    }

    /// Every fold's range, nested ones too, an outer one before those inside it (ADR 0229).
    /// O(f).
    pub(crate) fn every_fold(&self) -> Vec<Range<usize>> {
        self.folds.every()
    }

    /// The outermost folds that meet `range`, in order; an empty range meets the fold
    /// whose text holds its offset (ADR 0229). O(log f) plus the folds it gives.
    pub fn folds_in(&self, range: Range<usize>) -> impl Iterator<Item = Fold<'_>> + '_ {
        self.folds.folds_in(range)
    }

    /// Whether a conceal hides any of `range` (ADR 0244). O(log c).
    pub(crate) fn conceals_meet(&self, range: Range<usize>) -> bool {
        self.conceals
            .from(range.start)
            .next()
            .is_some_and(|conceal| conceal.start < range.end)
    }

    /// Whether the character at `offset` is hidden by a fold.
    pub fn is_folded(&self, offset: usize) -> bool {
        self.folds.is_folded(offset)
    }
}
