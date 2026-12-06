//! Tests that folds follow edits as Org 9.8's do in Emacs (ADR 0229, 4: each case below was
//! read from `emacs -Q --batch` on the same synthetic text), and that a fold map answers as a
//! plain model does: its folds, nested ones too, what is hidden, and display lines, both ways,
//! after random folds, unfolds and edits.
//!
//! Must not depend on: the editor or a window.

use proptest::prelude::*;

use super::*;
use crate::display_map::{DisplayMap, TabWidth};
use crate::rope::Rope;

/// A buffer with its display map, edited as a buffer edits it.
pub(super) struct Doc {
    text: String,
    rope: Rope,
    pub(super) map: DisplayMap,
}

impl Doc {
    pub(super) fn new(text: &str) -> Self {
        let rope = Rope::from(text);
        let map = DisplayMap::new(&rope, TabWidth::default());
        Self {
            text: text.to_owned(),
            rope,
            map,
        }
    }

    fn replace(&mut self, range: Range<usize>, with: &str) {
        self.replace_as(range, with, EditKind::Spliced);
    }

    pub(super) fn replace_as(&mut self, range: Range<usize>, with: &str, kind: EditKind) {
        self.text.replace_range(range.clone(), with);
        let edit = self.rope.replace(range.clone(), with);
        self.map
            .sync_replaced(&self.rope, &edit, range, with.len(), kind);
    }

    pub(super) fn folds(&self) -> Vec<Range<usize>> {
        self.map
            .snapshot()
            .folds_in(0..self.text.len())
            .map(|fold| fold.range)
            .collect()
    }

    /// The text with what is hidden in brackets, as the probes printed it.
    fn shown(&self) -> String {
        let snapshot = self.map.snapshot();
        let mut out = String::new();
        let mut hidden = false;
        for (index, c) in self.text.char_indices() {
            let now = snapshot.is_folded(index);
            if now != hidden {
                out.push(if now { '[' } else { ']' });
                hidden = now;
            }
            out.push(c);
        }
        if hidden {
            out.push(']');
        }
        out
    }
}

/// `* A\nbody1\nbody2\n* B\nb\n` with `* A`'s subtree folded as Org folds it: from the end of
/// `* A` to the end of `body2`.
fn subtree() -> Doc {
    let mut doc = Doc::new("* A\nbody1\nbody2\n* B\nb\n");
    assert!(doc.map.fold(3..15, " ▼"));
    assert_eq!(doc.shown(), "* A[\nbody1\nbody2]\n* B\nb\n");
    doc
}

#[test]
fn deleting_the_headers_line_break_keeps_the_rest_hidden() {
    let mut doc = subtree();
    doc.replace(3..4, "");
    assert_eq!(doc.shown(), "* A[body1\nbody2]\n* B\nb\n");
}

#[test]
fn deleting_from_the_header_into_the_fold_keeps_the_rest_hidden() {
    let mut doc = subtree();
    doc.replace(2..7, "");
    assert_eq!(doc.shown(), "* [y1\nbody2]\n* B\nb\n");
    let mut doc = subtree();
    doc.replace(1..6, "");
    assert_eq!(doc.shown(), "*[dy1\nbody2]\n* B\nb\n");
}

#[test]
fn text_inserted_at_either_end_shows() {
    let mut doc = subtree();
    doc.replace(3..3, "X");
    assert_eq!(doc.shown(), "* AX[\nbody1\nbody2]\n* B\nb\n");
    let mut doc = subtree();
    doc.replace(15..15, "Y");
    assert_eq!(doc.shown(), "* A[\nbody1\nbody2]Y\n* B\nb\n");
    let mut doc = subtree();
    doc.replace(16..16, "Z");
    assert_eq!(doc.shown(), "* A[\nbody1\nbody2]\nZ* B\nb\n");
}

#[test]
fn text_inserted_inside_is_hidden() {
    let mut doc = subtree();
    doc.replace(6..6, "M");
    assert_eq!(doc.shown(), "* A[\nboMdy1\nbody2]\n* B\nb\n");
    let mut doc = subtree();
    doc.replace(6..6, "\n");
    assert_eq!(doc.shown(), "* A[\nbo\ndy1\nbody2]\n* B\nb\n");
    let mut doc = subtree();
    doc.replace(9..9, "\n* C");
    assert_eq!(doc.shown(), "* A[\nbody1\n* C\nbody2]\n* B\nb\n");
}

#[test]
fn replacing_inside_stays_hidden() {
    let mut doc = subtree();
    doc.replace(4..8, "BODY");
    doc.replace(10..14, "BODY");
    assert_eq!(doc.shown(), "* A[\nBODY1\nBODY2]\n* B\nb\n");
}

#[test]
fn deleting_all_its_text_removes_it() {
    let mut doc = subtree();
    doc.replace(3..15, "");
    assert_eq!(doc.shown(), "* A\n* B\nb\n");
    assert!(doc.folds().is_empty());
}

#[test]
fn deleting_the_stars_or_the_line_break_after_keeps_it() {
    let mut doc = subtree();
    doc.replace(0..2, "");
    assert_eq!(doc.shown(), "A[\nbody1\nbody2]\n* B\nb\n");
    let mut doc = subtree();
    doc.replace(15..16, "");
    assert_eq!(doc.shown(), "* A[\nbody1\nbody2]* B\nb\n");
}

#[test]
fn undoing_an_edit_inside_hides_its_text_again() {
    let mut doc = subtree();
    doc.replace(4..10, "");
    assert_eq!(doc.shown(), "* A[\nbody2]\n* B\nb\n");
    doc.replace(4..4, "body1\n");
    assert_eq!(doc.shown(), "* A[\nbody1\nbody2]\n* B\nb\n");
}

#[test]
fn undoing_a_deletion_of_all_its_text_shows_it() {
    let mut doc = subtree();
    doc.replace(1..16, "");
    doc.replace(1..1, " A\nbody1\nbody2\n");
    assert_eq!(doc.shown(), "* A\nbody1\nbody2\n* B\nb\n");
}

#[test]
fn folding_keeps_the_folds_inside_folded() {
    // A drawer folded, then its subtree: showing the subtree leaves the drawer folded.
    let mut doc = Doc::new("* A\n:P:\n:a: 1\n:END:\ntext\n* B\n");
    assert!(doc.map.fold(7..19, "…"));
    assert!(doc.map.fold(3..24, " ▼"));
    assert_eq!(doc.folds(), vec![3..24]);
    assert!(doc.map.unfold(3..3));
    assert_eq!(doc.folds(), vec![7..19]);
    // The other way round: a fold inside a fold goes inside it.
    let mut doc = Doc::new("* A\n:P:\n:a: 1\n:END:\ntext\n* B\n");
    assert!(doc.map.fold(3..24, " ▼"));
    assert!(doc.map.fold(7..19, "…"));
    assert_eq!(doc.folds(), vec![3..24]);
    let snapshot = doc.map.snapshot();
    let (inner, base) = snapshot.folds.inner_at(10).unwrap();
    assert_eq!(base, 3);
    assert_eq!(
        inner
            .folds_in(0..21)
            .map(|fold| fold.range)
            .collect::<Vec<_>>(),
        vec![4..16]
    );
    assert!(doc.map.unfold(10..10));
    assert_eq!(doc.folds(), vec![7..19]);
    assert_eq!(doc.shown(), "* A\n:P:[\n:a: 1\n:END:]\ntext\n* B\n");
}

#[test]
fn folding_a_folds_range_again_changes_its_placeholder() {
    let mut doc = Doc::new("abcdefgh");
    assert!(doc.map.fold(1..5, "x"));
    assert!(doc.map.fold(1..5, "y"));
    let snapshot = doc.map.snapshot();
    let folds: Vec<_> = snapshot.folds_in(0..8).collect();
    assert_eq!(folds.len(), 1);
    assert_eq!(folds[0].placeholder, "y");
    assert!(doc.map.unfold(1..5));
    assert!(doc.folds().is_empty());
}

#[test]
fn touching_folds_stay_two_and_show_one_placeholder() {
    let mut doc = Doc::new("abcdefgh");
    assert!(doc.map.fold(3..5, "y"));
    assert!(doc.map.fold(1..3, "x"));
    assert_eq!(doc.folds(), vec![1..3, 3..5]);
    let snapshot = doc.map.snapshot();
    let run = |offset, ending| {
        snapshot
            .folds
            .run_at(offset, ending)
            .map(|fold| (fold.range, fold.placeholder))
    };
    assert_eq!(run(1, false), Some((1..5, "x")));
    assert_eq!(run(4, false), Some((1..5, "x")));
    assert_eq!(run(5, true), Some((1..5, "x")));
    assert_eq!(run(0, false), None);
    assert_eq!(run(5, false), None);
    assert_eq!(run(1, true), None);
    assert!(doc.map.unfold(4..4));
    assert_eq!(doc.folds(), vec![1..3]);
}

#[test]
fn folds_that_an_edit_makes_touch_stay_two() {
    let mut doc = Doc::new("abcdefgh");
    assert!(doc.map.fold(1..3, "x"));
    assert!(doc.map.fold(4..6, "y"));
    doc.replace(3..4, "");
    assert_eq!(doc.folds(), vec![1..3, 3..5]);
}

#[test]
fn a_fold_that_crosses_another_takes_it_in() {
    let mut doc = Doc::new("abcdefgh");
    assert!(doc.map.fold(1..4, "x"));
    assert!(doc.map.fold(3..6, "y"));
    assert_eq!(doc.folds(), vec![1..6]);
    assert!(doc.map.unfold(5..5));
    assert_eq!(doc.folds(), vec![1..4]);
}

#[test]
fn folds_inside_a_fold_follow_its_edits() {
    // `* A` folded with its drawer folded inside.
    let mut doc = Doc::new("* A\n:P:\n:a: 1\n:END:\ntext\n* B\n");
    assert!(doc.map.fold(7..19, "…"));
    assert!(doc.map.fold(3..24, " ▼"));
    // Inside the drawer, before it, at the outer fold's start, after the outer fold.
    doc.replace(10..10, "zz");
    doc.replace(5..5, "Q");
    doc.replace(3..3, "R");
    doc.replace(31..31, "S");
    assert_eq!(doc.folds(), vec![4..28]);
    assert!(doc.map.unfold(4..4));
    assert_eq!(doc.folds(), vec![9..23]);
    assert_eq!(doc.text, "* AR\n:QP:\n:azz: 1\n:END:\ntext\n* SB\n");
}

#[test]
fn unfolding_shows_whole_folds() {
    let mut doc = Doc::new("* A\nx\n* B\ny\n* C\nz\n");
    assert!(doc.map.fold(3..5, "…"));
    assert!(doc.map.fold(9..11, "…"));
    assert!(doc.map.fold(15..17, "…"));
    assert!(doc.map.unfold(10..16));
    assert_eq!(doc.folds(), vec![3..5]);
    assert!(!doc.map.unfold(6..9));
    // An empty range at a fold's start meets it, one at its end does not.
    assert!(!doc.map.unfold(5..5));
    assert!(doc.map.unfold(3..3));
    assert!(doc.folds().is_empty());
}

#[test]
fn a_fold_that_hides_nothing_or_an_unfit_placeholder_is_refused() {
    let mut doc = Doc::new("abc\ndef\n");
    assert!(!doc.map.fold(2..2, "…"));
    // A range that ends before it starts.
    assert!(!doc.map.fold(Range { start: 5, end: 2 }, "…"));
    assert!(!doc.map.fold(0..2, "a\nb"));
    assert!(!doc.map.fold(0..2, "\u{202e}x"));
    assert!(!doc.map.fold(0..2, "\u{1b}[31m"));
    assert!(!doc.map.fold(0..2, &"x".repeat(MAX_PLACEHOLDER_BYTES + 1)));
    assert!(doc.map.fold(0..2, &"x".repeat(MAX_PLACEHOLDER_BYTES)));
}

#[test]
fn a_fold_inside_a_wide_cluster_goes_to_its_start() {
    let mut doc = Doc::new("a\r\nb\r\nc");
    // Between `\r` and `\n`, both ends go to the line break's start.
    assert!(doc.map.fold(2..5, "…"));
    assert_eq!(doc.folds(), vec![1..4]);
}

#[test]
fn display_lines_join_a_folds_lines() {
    let doc = subtree();
    let snapshot = doc.map.snapshot();
    let (folds, tab) = (&snapshot.folds, &snapshot.tab_map);
    assert_eq!(folds.line_count(tab), 4);
    assert_eq!(
        (0..=doc.text.len())
            .map(|offset| folds.line_of(offset, tab))
            .collect::<Vec<_>>(),
        [
            0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 3
        ]
    );
    assert_eq!(
        (0..4)
            .map(|line| folds.line_start(line, tab))
            .collect::<Vec<_>>(),
        [0, 16, 20, 22]
    );
}

#[test]
fn text_after_a_folds_end_joins_its_line() {
    let mut doc = subtree();
    doc.replace(15..15, "Y");
    let snapshot = doc.map.snapshot();
    let (folds, tab) = (&snapshot.folds, &snapshot.tab_map);
    assert_eq!(folds.line_of(14, tab), 0);
    assert_eq!(folds.line_of(15, tab), 0);
    assert_eq!(folds.line_of(16, tab), 0);
    assert_eq!(folds.line_start(1, tab), 17);
}

// The model.

/// Every fold, nested ones too, as a plain range in the order folded, folded and edited as
/// the map should. Of two with the same range, the one folded first holds the other.
#[derive(Clone, Debug, Default)]
struct Model {
    folds: Vec<Range<usize>>,
}

/// Whether two ranges overlap with neither holding the other.
fn crosses(a: &Range<usize>, b: &Range<usize>) -> bool {
    let overlap = a.start < b.end && b.start < a.end;
    let holds = |x: &Range<usize>, y: &Range<usize>| x.start <= y.start && y.end <= x.end;
    overlap && !holds(a, b) && !holds(b, a)
}

impl Model {
    fn fold(&mut self, range: Range<usize>) {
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

    fn unfold(&mut self, range: Range<usize>) {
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
    fn edit(&mut self, replaced: Range<usize>, inserted: usize, replace: bool) {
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

    /// The outermost folds, in order.
    fn outer(&self) -> Vec<Range<usize>> {
        let mut folds: Vec<Range<usize>> = (0..self.folds.len())
            .filter(|&index| self.outermost(index))
            .map(|index| self.folds[index].clone())
            .collect();
        folds.sort_by_key(|fold| fold.start);
        folds
    }

    fn hides(&self, offset: usize) -> bool {
        self.folds.iter().any(|fold| fold.contains(&offset))
    }

    /// Where display lines start: after each line break that shows.
    fn line_starts(&self, text: &str) -> Vec<usize> {
        let mut starts = vec![0];
        for (index, byte) in text.bytes().enumerate() {
            if byte == b'\n' && !self.hides(index) {
                starts.push(index + 1);
            }
        }
        starts
    }

    fn line_of(&self, text: &str, offset: usize) -> usize {
        self.line_starts(text)
            .partition_point(|&start| start <= offset)
            - 1
    }
}

#[derive(Clone, Debug)]
enum Op {
    Fold(usize, usize),
    Unfold(usize, usize),
    Edit(usize, usize, String, bool),
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        3 => (any::<usize>(), any::<usize>()).prop_map(|(a, b)| Op::Fold(a, b)),
        1 => (any::<usize>(), any::<usize>()).prop_map(|(a, b)| Op::Unfold(a, b)),
        4 => (any::<usize>(), 0..4usize, "[ab\n日]{0,4}", any::<bool>())
            .prop_map(|(a, len, text, replace)| Op::Edit(a, len, text, replace)),
    ]
}

/// The offset `pick` chooses among `text`'s character boundaries.
fn boundary(text: &str, pick: usize) -> usize {
    let count = text.chars().count() + 1;
    text.char_indices()
        .map(|(index, _)| index)
        .chain([text.len()])
        .nth(pick % count)
        .unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn answers_as_the_model(text in "[ab\n日]{0,40}", ops in prop::collection::vec(op(), 0..24)) {
        let mut doc = Doc::new(&text);
        let mut model = Model::default();
        for op in ops {
            match op {
                Op::Fold(a, b) => {
                    let (a, b) = (boundary(&doc.text, a), boundary(&doc.text, b));
                    let folded = doc.map.fold(a.min(b)..a.max(b), "…");
                    prop_assert_eq!(folded, a != b);
                    if a != b {
                        model.fold(a.min(b)..a.max(b));
                    }
                }
                Op::Unfold(a, b) => {
                    let (a, b) = (boundary(&doc.text, a), boundary(&doc.text, b));
                    doc.map.unfold(a.min(b)..a.max(b));
                    model.unfold(a.min(b)..a.max(b));
                }
                Op::Edit(a, len, with, replace) => {
                    let a = boundary(&doc.text, a);
                    let chars = doc.text[a..].chars().take(len).map(char::len_utf8).sum::<usize>();
                    let kind = if replace { EditKind::Replaced } else { EditKind::Spliced };
                    doc.replace_as(a..a + chars, &with, kind);
                    model.edit(a..a + chars, with.len(), replace);
                }
            }
            prop_assert_eq!(doc.folds(), model.outer());
            let snapshot = doc.map.snapshot();
            let (folds, tab) = (&snapshot.folds, &snapshot.tab_map);
            let starts = model.line_starts(&doc.text);
            prop_assert_eq!(folds.line_count(tab), starts.len());
            for (line, start) in starts.iter().enumerate() {
                prop_assert_eq!(folds.line_start(line, tab), *start, "line {}", line);
                prop_assert_eq!(folds.line_start_by_search(line, tab), *start, "line {}", line);
            }
            // Past the last display line: its start.
            let last = starts.last().copied().unwrap_or(0);
            prop_assert_eq!(folds.line_start(starts.len() + 3, tab), last);
            for offset in 0..=doc.text.len() {
                prop_assert_eq!(snapshot.is_folded(offset), model.hides(offset));
                prop_assert_eq!(
                    folds.line_of(offset, tab),
                    model.line_of(&doc.text, offset),
                    "offset {}", offset
                );
            }
        }
    }
}

/// 20,000 folds, then an edit at every hundredth: each stays O(log f) plus the folds it
/// meets, so the whole takes well under a second even in a debug build.
#[test]
fn many_folds_cost_little_each() {
    let text = "* h\nbody\n".repeat(20_000);
    let mut doc = Doc::new(&text);
    let started = std::time::Instant::now();
    for index in 0..20_000 {
        assert!(doc.map.fold(index * 9 + 3..index * 9 + 8, " ▼"));
    }
    for index in (0..20_000).step_by(100).rev() {
        doc.replace(index * 9 + 5..index * 9 + 5, "x");
    }
    let snapshot = doc.map.snapshot();
    assert_eq!(snapshot.folds.line_count(&snapshot.tab_map), 20_001);
    assert_eq!(
        snapshot.folds.line_start(10_000, &snapshot.tab_map),
        10_000 * 9 + 100
    );
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
}
