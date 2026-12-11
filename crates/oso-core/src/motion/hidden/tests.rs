//! Tests of motion over folds (ADR 0229, 5): a placeholder of several clusters is one step,
//! from the fold's start to its end and back, with a count as with single steps; no stop is
//! inside a fold; and point a command left inside one goes to its edge as Emacs's point
//! adjustment takes it, and `C-a` and `C-e` go as mwim does through each mode's line functions.
//! The Emacs results are from Emacs 32 and Org 9.8.10 in `emacs -Q --batch`, on the synthetic
//! text here. The oso crate's `fold-org-*` Emacs probes replay them through the keys (ADR 0273).
//!
//! Must not depend on: `buffer`, `window` or `editor`.

use proptest::prelude::*;

use super::super::{
    MwimLines, WalkBudget, move_clusters, next_cluster, prev_cluster, toggle_line_end,
    toggle_line_start,
};
use super::out_of_folds;
use crate::display_map::{DisplayMap, DisplaySnapshot, TabWidth};
use crate::rope::Rope;
use crate::selection::Selection;

/// `text` with each of `folds` folded behind its placeholder, in order.
fn folded(text: &str, folds: &[(usize, usize, &str)]) -> DisplaySnapshot {
    let mut map = DisplayMap::new(&Rope::from(text), TabWidth::default());
    for &(start, end, placeholder) in folds {
        assert!(map.fold(start..end, placeholder));
    }
    map.snapshot()
}

// A heading, its body folded at 3..17, and the next heading.
const TEXT: &str = "* A\nbody a\nmore a\n* B\n";

const PLACEHOLDERS: [&str; 4] = ["...", " ▼", "…", "a b c"];

#[test]
fn a_placeholder_is_one_step_each_way() {
    for placeholder in PLACEHOLDERS {
        let d = folded(TEXT, &[(3, 17, placeholder)]);
        assert_eq!(next_cluster(&d, 2), Some(3), "{placeholder:?}");
        assert_eq!(
            next_cluster(&d, 3),
            Some(17),
            "{placeholder:?}: C-f at the start"
        );
        assert_eq!(
            next_cluster(&d, 17),
            Some(18),
            "{placeholder:?}: past the line break"
        );
        assert_eq!(prev_cluster(&d, 18), Some(17), "{placeholder:?}");
        assert_eq!(
            prev_cluster(&d, 17),
            Some(3),
            "{placeholder:?}: C-b at the end"
        );
        assert_eq!(prev_cluster(&d, 3), Some(2), "{placeholder:?}");
        for (from, n, to) in [(0, 4, 17), (0, 5, 18), (18, -2, 3), (17, -2, 2)] {
            let mut selection = Selection::at(from);
            let moved = move_clusters(&d, &mut selection, n, &mut WalkBudget::new());
            assert_eq!(
                (moved, selection.cursor),
                (Ok(()), to),
                "{placeholder:?}: {n} from {from}"
            );
        }
    }
}

#[test]
fn point_left_inside_a_fold_goes_to_its_edge_as_emacs_takes_it() {
    let d = folded("* A\nbody a\nmore a tail\n* B\n", &[(3, 17, "...")]);
    let out = |from, to| out_of_folds(&d, from, to);
    // `beginning-of-line` from the fold's end, and from the text after it on its row.
    assert_eq!(out(17, 11), 3);
    assert_eq!(out(20, 11), 17);
    // From before the fold into it: back to its start; from its start on: to its end.
    assert_eq!(out(0, 8), 3);
    assert_eq!(out(3, 8), 17);
    assert_eq!(out(0, 3), 3, "a fold's edge is no inside");
    assert_eq!(out(0, 17), 17);
    // Folds that touch are one run.
    let d = folded(TEXT, &[(3, 10, "..."), (10, 17, "...")]);
    assert_eq!(out_of_folds(&d, 0, 12), 3);
    assert_eq!(out_of_folds(&d, 3, 5), 17);
}

/// Where `C-e` (`end`) or `C-a` puts a cursor at `from`, pressed `times`, as `lines` reads.
fn mwim(d: &DisplaySnapshot, from: usize, end: bool, lines: MwimLines, times: usize) -> usize {
    let mut selection = Selection::at(from);
    for _ in 0..times {
        let budget = &mut WalkBudget::new();
        if end {
            toggle_line_end(d, &mut selection, 1, lines, None, budget);
        } else {
            toggle_line_start(d, &mut selection, 1, lines, budget);
        }
    }
    selection.cursor
}

#[test]
fn mwim_goes_as_emacss_end_of_line_and_beginning_of_line_take_it() {
    let text = "* A\nbody a\nmore a tail  \n* B\n";
    for placeholder in PLACEHOLDERS {
        let d = folded(text, &[(3, 17, placeholder)]);
        let buffer = |from, end, times| mwim(&d, from, end, MwimLines::Buffer, times);
        // `end-of-line` on the heading: the fold's start, both times.
        assert_eq!(buffer(0, true, 1), 3, "{placeholder:?}");
        assert_eq!(buffer(0, true, 2), 3, "{placeholder:?}");
        // From the fold's end: its buffer line's code end, then its end, after the fold.
        assert_eq!(buffer(17, true, 1), 22, "{placeholder:?}");
        assert_eq!(buffer(17, true, 2), 24, "{placeholder:?}");
        // `beginning-of-line` from the fold's end goes into it, so to its start; then the
        // heading's start. From the text after it: to its end.
        assert_eq!(buffer(17, false, 1), 3, "{placeholder:?}");
        assert_eq!(buffer(17, false, 2), 0, "{placeholder:?}");
        assert_eq!(buffer(20, false, 1), 17, "{placeholder:?}");
    }
}

#[test]
fn mwim_in_org_goes_as_orgs_end_of_line_and_beginning_of_line() {
    // Org 9.8.10, `org-special-ctrl-a/e` nil: `org-end-of-line` on a folded heading goes to
    // the heading's end, before the fold, from anywhere on its row; `org-beginning-of-line`
    // to its start.
    let text = "* A tags\nbody a\nmore a tail\n* B\nbody b\n";
    for placeholder in PLACEHOLDERS {
        let d = folded(text, &[(8, 27, placeholder)]);
        let org = |from, end, times| mwim(&d, from, end, MwimLines::Display, times);
        for from in [0, 4, 8, 27] {
            assert_eq!(org(from, true, 1), 8, "{placeholder:?} from {from}");
            assert_eq!(org(from, true, 2), 8, "{placeholder:?} from {from}");
        }
        assert_eq!(org(27, false, 1), 0, "{placeholder:?}");
        assert_eq!(org(8, false, 2), 0, "{placeholder:?}");
    }
}

/// Text of words, blanks and line breaks, and folds over it with placeholders of one cluster
/// and of several.
fn text_and_folds() -> impl Strategy<Value = (String, Vec<(usize, usize, usize)>)> {
    "[ab \n日]{1,40}".prop_flat_map(|text| {
        let len = text.len();
        let folds = prop::collection::vec((0..=len, 0..=len, 0..PLACEHOLDERS.len()), 0..4);
        (Just(text), folds)
    })
}

/// `text` folded where `folds` say, each range moved to character boundaries; folds that
/// hide nothing are left out.
fn display_of(text: &str, folds: &[(usize, usize, usize)]) -> DisplaySnapshot {
    let floor = |at: usize| {
        (0..=at)
            .rev()
            .find(|&at| text.is_char_boundary(at))
            .unwrap_or(0)
    };
    let mut map = DisplayMap::new(&Rope::from(text), TabWidth::default());
    for &(a, b, placeholder) in folds {
        let (a, b) = (floor(a.min(b)), floor(a.max(b)));
        map.fold(a..b, PLACEHOLDERS[placeholder]);
    }
    map.snapshot()
}

proptest! {
    /// Forward and backward stops are the same, none is inside a fold, and a count ends
    /// where as many single steps do, each way.
    #[test]
    fn stops_over_folds_are_consistent((text, folds) in text_and_folds(), n in 1usize..12) {
        let d = display_of(&text, &folds);
        let mut forward = vec![0];
        while let Some(next) = next_cluster(&d, *forward.last().unwrap()) {
            prop_assert!(next > *forward.last().unwrap());
            forward.push(next);
        }
        let mut backward = vec![*forward.last().unwrap()];
        while let Some(prev) = prev_cluster(&d, *backward.last().unwrap()) {
            prop_assert!(prev < *backward.last().unwrap());
            backward.push(prev);
        }
        backward.reverse();
        prop_assert_eq!(&forward, &backward);
        for &stop in &forward {
            let inside = d.hidden_run(stop, false).is_some_and(|run| run.start < stop);
            prop_assert!(!inside, "{} is inside a fold", stop);
        }
        for (index, &from) in forward.iter().enumerate() {
            let (ahead, back) = (forward.get(index + n), index.checked_sub(n).map(|at| forward[at]));
            let mut selection = Selection::at(from);
            let moved = move_clusters(&d, &mut selection, n as isize, &mut WalkBudget::new());
            if let Some(&ahead) = ahead {
                prop_assert_eq!((moved, selection.cursor), (Ok(()), ahead), "{} from {}", n, from);
            }
            let mut selection = Selection::at(from);
            let moved = move_clusters(&d, &mut selection, -(n as isize), &mut WalkBudget::new());
            if let Some(back) = back {
                prop_assert_eq!((moved, selection.cursor), (Ok(()), back), "-{} from {}", n, from);
            }
        }
    }
}
