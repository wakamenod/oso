//! A plain model of a fold map for its property test: every fold, nested ones too, as a range,
//! folded, shown, folded again and edited as the map should.
//!
//! Must not depend on: the editor or a window.

use std::ops::Range;

/// Every fold, nested ones too, as a plain range in the order folded, folded and edited as
/// the map should. Of two with the same range, the one folded first holds the other.
#[derive(Clone, Debug, Default)]
pub(super) struct Model {
    folds: Vec<Range<usize>>,
}

/// Whether two ranges overlap with neither holding the other.
fn crosses(a: &Range<usize>, b: &Range<usize>) -> bool {
    let overlap = a.start < b.end && b.start < a.end;
    let holds = |x: &Range<usize>, y: &Range<usize>| x.start <= y.start && y.end <= x.end;
    overlap && !holds(a, b) && !holds(b, a)
}

impl Model {
    pub(super) fn fold(&mut self, range: Range<usize>) {
        if self.folds.contains(&range) {
            return;
        }
        let mut union = range;
        loop {
            let before = union.clone();
            for fold in &self.folds {
                if crosses(fold, &union) {
                    union = union.start.min(fold.start)..union.end.max(fold.end);
                }
            }
            if union == before {
                break;
            }
        }
        self.folds.push(union);
    }

    /// Whether fold `index` is inside no other.
    fn outermost(&self, index: usize) -> bool {
        let fold = &self.folds[index];
        !self.folds.iter().enumerate().any(|(other, outer)| {
            other != index
                && outer.start <= fold.start
                && fold.end <= outer.end
                && (outer != fold || other < index)
        })
    }

    pub(super) fn unfold(&mut self, range: Range<usize>) {
        let end = range.end.max(range.start + 1);
        let shown: Vec<bool> = (0..self.folds.len())
            .map(|index| {
                let fold = &self.folds[index];
                self.outermost(index) && fold.start < end && fold.end > range.start
            })
            .collect();
        let mut index = 0;
        self.folds.retain(|_| {
            index += 1;
            !shown[index - 1]
        });
    }

    /// Each position moves as a marker would: a start goes after text inserted at it, an
    /// end stays before it.
    /// Every fold's ends as markers through an edit: a deletion and then an insertion, at
    /// which a start advances and an end does not; or, `replace`d, as Emacs's
    /// `adjust_markers_for_replace` moves them, unless it replaced nothing.
    pub(super) fn edit(&mut self, replaced: Range<usize>, inserted: usize, replace: bool) {
        let (a, b) = (replaced.start, replaced.end);
        if replace && b > a {
            let moved = |x: usize| {
                if x >= b {
                    x - (b - a) + inserted
                } else if x > a {
                    a
                } else {
                    x
                }
            };
            self.folds = self
                .folds
                .iter()
                .map(|fold| moved(fold.start)..moved(fold.end))
                .filter(|fold| fold.start < fold.end)
                .collect();
            return;
        }
        let moved = |x: usize, advances: bool| {
            let x = if x <= a {
                x
            } else if x < b {
                a
            } else {
                x - (b - a)
            };
            if x > a || (x == a && advances) {
                x + inserted
            } else {
                x
            }
        };
        self.folds = self
            .folds
            .iter()
            .map(|fold| moved(fold.start, true)..moved(fold.end, false))
            .filter(|fold| fold.start < fold.end)
            .collect();
    }

    /// Every fold inside `range` goes unless [`kept`] keeps it, then `folds` clipped to it
    /// come in, one after another.
    pub(super) fn refold(&mut self, range: Range<usize>, folds: &[Range<usize>]) {
        self.folds
            .retain(|fold| !(range.start <= fold.start && fold.end <= range.end) || kept(fold));
        for fold in folds {
            let fold = fold.start.max(range.start).min(range.end)..fold.end.min(range.end);
            if fold.start < fold.end {
                self.fold(fold);
            }
        }
    }

    /// The outermost folds, in order.
    pub(super) fn outer(&self) -> Vec<Range<usize>> {
        let mut folds: Vec<Range<usize>> = (0..self.folds.len())
            .filter(|&index| self.outermost(index))
            .map(|index| self.folds[index].clone())
            .collect();
        folds.sort_by_key(|fold| fold.start);
        folds
    }

    pub(super) fn hides(&self, offset: usize) -> bool {
        self.folds.iter().any(|fold| fold.contains(&offset))
    }

    /// Where display lines start: after each line break that shows.
    pub(super) fn line_starts(&self, text: &str) -> Vec<usize> {
        let mut starts = vec![0];
        for (index, byte) in text.bytes().enumerate() {
            if byte == b'\n' && !self.hides(index) {
                starts.push(index + 1);
            }
        }
        starts
    }

    pub(super) fn line_of(&self, text: &str, offset: usize) -> usize {
        self.line_starts(text)
            .partition_point(|&start| start <= offset)
            - 1
    }
}

/// Which folds a refold in the model and in the map keeps: an arbitrary third of them.
pub(super) fn kept(fold: &Range<usize>) -> bool {
    (fold.start + fold.end).is_multiple_of(3)
}
