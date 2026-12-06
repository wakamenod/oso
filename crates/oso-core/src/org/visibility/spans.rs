//! Hidden spans of one kind of fold, as Org's folds of one kind hide text: hiding and showing
//! ranges of them, for [`super`] to follow Org's visibility commands with.
//!
//! Must not depend on: `buffer`, `syntax` or `display_map`.
//!
//! The spans are sorted and apart: two that touch are one, as text that two folds of one kind
//! hide side by side is one run of it. Each change is O(log s) plus the spans it moves; a batch
//! of them is one pass.

use std::ops::Range;

/// Hidden ranges, sorted and apart, none empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Spans(Vec<Range<usize>>);

impl Spans {
    /// `ranges`, in any order, joined where they meet or touch; empty ones are left out.
    pub(super) fn new(mut ranges: Vec<Range<usize>>) -> Self {
        ranges.retain(|range| range.start < range.end);
        ranges.sort_by_key(|range| range.start);
        let mut spans: Vec<Range<usize>> = Vec::with_capacity(ranges.len());
        for range in ranges {
            match spans.last_mut() {
                Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
                _ => spans.push(range),
            }
        }
        Self(spans)
    }

    /// The spans, in order.
    pub(super) fn ranges(&self) -> &[Range<usize>] {
        &self.0
    }

    /// Hides `range` too.
    pub(super) fn hide(&mut self, range: Range<usize>) {
        if range.start >= range.end {
            return;
        }
        let first = self.0.partition_point(|span| span.end < range.start);
        let past = self.0.partition_point(|span| span.start <= range.end);
        let mut joined = range;
        if first < past {
            joined.start = joined.start.min(self.0[first].start);
            joined.end = joined.end.max(self.0[past - 1].end);
        }
        self.0.splice(first..past, [joined]);
    }

    /// Shows `range`: the spans lose what they hid of it.
    pub(super) fn show(&mut self, range: Range<usize>) {
        if range.start >= range.end {
            return;
        }
        let first = self.0.partition_point(|span| span.end <= range.start);
        let past = self.0.partition_point(|span| span.start < range.end);
        if first >= past {
            return;
        }
        let mut kept = Vec::with_capacity(2);
        if self.0[first].start < range.start {
            kept.push(self.0[first].start..range.start);
        }
        if self.0[past - 1].end > range.end {
            kept.push(range.end..self.0[past - 1].end);
        }
        self.0.splice(first..past, kept);
    }

    /// Shows every range of `ranges` in one pass, O(s + r log r).
    pub(super) fn show_all(&mut self, ranges: Vec<Range<usize>>) {
        let shown = Self::new(ranges);
        if shown.0.is_empty() {
            return;
        }
        let mut out = Vec::with_capacity(self.0.len() + shown.0.len());
        let mut cuts = shown.0.iter().peekable();
        for span in std::mem::take(&mut self.0) {
            let mut start = span.start;
            while let Some(cut) = cuts.peek() {
                if cut.end <= start {
                    cuts.next();
                    continue;
                }
                if cut.start >= span.end {
                    break;
                }
                if cut.start > start {
                    out.push(start..cut.start);
                }
                start = start.max(cut.end);
                if cut.end > span.end {
                    break;
                }
                cuts.next();
            }
            if start < span.end {
                out.push(start..span.end);
            }
        }
        self.0 = out;
    }

    /// Hides every range of `ranges` too, in one pass.
    pub(super) fn hide_all(&mut self, ranges: Vec<Range<usize>>) {
        if ranges.is_empty() {
            return;
        }
        let mut all = std::mem::take(&mut self.0);
        all.extend(ranges);
        *self = Self::new(all);
    }

    /// The span that holds the byte at `offset`.
    pub(super) fn holding(&self, offset: usize) -> Option<Range<usize>> {
        let at = self.0.partition_point(|span| span.end <= offset);
        self.0.get(at).filter(|span| span.start <= offset).cloned()
    }

    /// Where the first span that starts past `offset` starts.
    pub(super) fn next_start(&self, offset: usize) -> Option<usize> {
        let at = self.0.partition_point(|span| span.start <= offset);
        self.0.get(at).map(|span| span.start)
    }

    /// The spans that meet `range`, a span that ends at its start not among them.
    pub(super) fn meeting(&self, range: Range<usize>) -> &[Range<usize>] {
        let first = self.0.partition_point(|span| span.end <= range.start);
        let past = self.0.partition_point(|span| span.start < range.end);
        &self.0[first..past.max(first)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// What a set of offsets says the spans hide.
    fn hidden(spans: &Spans, len: usize) -> Vec<bool> {
        (0..len).map(|at| spans.holding(at).is_some()).collect()
    }

    #[derive(Clone, Debug)]
    enum Op {
        Hide(usize, usize),
        Show(usize, usize),
        ShowAll(Vec<(usize, usize)>),
        HideAll(Vec<(usize, usize)>),
    }

    fn op() -> impl Strategy<Value = Op> {
        let range = (0..40usize, 0..40usize);
        prop_oneof![
            range.clone().prop_map(|(a, b)| Op::Hide(a, b)),
            range.clone().prop_map(|(a, b)| Op::Show(a, b)),
            prop::collection::vec(range.clone(), 0..5).prop_map(Op::ShowAll),
            prop::collection::vec(range, 0..5).prop_map(Op::HideAll),
        ]
    }

    proptest! {
        /// Spans answer as a set of hidden offsets does, and stay sorted, apart and not empty.
        #[test]
        fn spans_answer_as_a_set_of_offsets(ops in prop::collection::vec(op(), 0..20)) {
            let len = 40;
            let mut spans = Spans::default();
            let mut model = vec![false; len];
            let ordered = |a: usize, b: usize| a.min(b)..a.max(b);
            for op in ops {
                match op {
                    Op::Hide(a, b) => {
                        spans.hide(ordered(a, b));
                        model[ordered(a, b)].fill(true);
                    }
                    Op::Show(a, b) => {
                        spans.show(ordered(a, b));
                        model[ordered(a, b)].fill(false);
                    }
                    Op::ShowAll(ranges) => {
                        for &(a, b) in &ranges {
                            model[ordered(a, b)].fill(false);
                        }
                        spans.show_all(ranges.iter().map(|&(a, b)| ordered(a, b)).collect());
                    }
                    Op::HideAll(ranges) => {
                        for &(a, b) in &ranges {
                            model[ordered(a, b)].fill(true);
                        }
                        spans.hide_all(ranges.iter().map(|&(a, b)| ordered(a, b)).collect());
                    }
                }
                prop_assert_eq!(hidden(&spans, len), model.clone());
                for pair in spans.ranges().windows(2) {
                    prop_assert!(pair[0].end < pair[1].start);
                }
                prop_assert!(spans.ranges().iter().all(|span| span.start < span.end));
                for at in 0..len {
                    let next = (at + 1..len).find(|&b| model[b] && !model[b - 1]);
                    prop_assert_eq!(spans.next_start(at), next);
                }
            }
        }
    }
}
