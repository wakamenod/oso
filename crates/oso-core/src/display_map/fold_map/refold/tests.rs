//! Tests of folding a stretch again in one batch: which folds go, which stay and how the new
//! ones nest with them, as Org's visibility commands need it (ADR 0228, step 10). The random
//! cases against a plain model are in the fold map's tests.
//!
//! Must not depend on: the editor or a window.

use std::ops::Range;

use super::super::tests::Doc;

/// `* A`, its drawer, a body and `** A1`, then `* B`.
const TEXT: &str = "* A\n:LOG:\nl\n:END:\nbody\n** A1\nx\n* B\nb\n";

fn at(needle: &str) -> usize {
    TEXT.find(needle).unwrap()
}

/// The drawer's fold: from the end of `:LOG:` to the end of `:END:`.
fn drawer() -> Range<usize> {
    at(":LOG:") + 5..at(":END:") + 5
}

#[test]
fn the_folds_it_does_not_keep_go_and_the_new_ones_nest_with_those_it_keeps() {
    let mut doc = Doc::new(TEXT);
    assert!(doc.map.fold(drawer(), " ▼"));
    // `* A`'s subtree, folded: the drawer goes inside it.
    let subtree = 3..at("\n* B");
    let keep = |fold: &Range<usize>| *fold == drawer();
    assert!(
        doc.map
            .refold(0..TEXT.len(), &keep, std::slice::from_ref(&subtree), " ▼")
    );
    assert_eq!(doc.folds(), std::slice::from_ref(&subtree));
    assert_eq!(
        doc.shown(),
        "* A[\n:LOG:\nl\n:END:\nbody\n** A1\nx]\n* B\nb\n"
    );
    // Its children shown: the body and `** A1`'s line show, the drawer is still folded.
    let a1 = at("** A1") + 5..at("\n* B");
    assert!(
        doc.map
            .refold(subtree.clone(), &keep, std::slice::from_ref(&a1), " ▼")
    );
    assert_eq!(doc.folds(), [drawer(), a1.clone()]);
    // All of it: only the drawer stays.
    assert!(doc.map.refold(subtree, &keep, &[], " ▼"));
    assert_eq!(doc.folds(), [drawer()]);
}

#[test]
fn a_fold_that_reaches_past_the_range_stays_and_nothing_else_changes_nothing() {
    let mut doc = Doc::new(TEXT);
    assert!(doc.map.fold(3..at("* B"), " ▼"));
    assert!(doc.map.fold(drawer(), "…"));
    // The drawer is inside the range, and goes; the fold around it reaches past and stays.
    assert!(doc.map.refold(drawer(), &|_| false, &[], " ▼"));
    let outer = 3..at("* B");
    assert_eq!(doc.folds(), std::slice::from_ref(&outer));
    assert_eq!(doc.map.snapshot().folds_in(4..5).count(), 1);
    // Nothing inside, nothing new: false.
    assert!(!doc.map.refold(at("* B")..TEXT.len(), &|_| false, &[], " ▼"));
    assert!(!doc.map.refold(5..5, &|_| false, &[], " ▼"));
}

#[test]
fn new_folds_are_clipped_joined_where_they_cross_and_refused_with_a_bad_placeholder() {
    let mut doc = Doc::new(TEXT);
    let b = at("* B");
    // Clipped to the range; the two that cross are one fold.
    assert!(
        doc.map
            .refold(3..b, &|_| true, &[0..10, 8..14, b - 2..b + 3], " ▼")
    );
    assert_eq!(doc.folds(), [3..14, b - 2..b]);
    // A placeholder `fold` refuses changes nothing when a fold would come.
    let before = doc.folds();
    let first = 0..2;
    assert!(!doc.map.refold(
        0..TEXT.len(),
        &|_| false,
        std::slice::from_ref(&first),
        "a\nb"
    ));
    assert_eq!(doc.folds(), before);
    // With none to come, it is not read.
    assert!(doc.map.refold(0..TEXT.len(), &|_| false, &[], "a\nb"));
    assert!(doc.folds().is_empty());
}

/// 100,000 headings folded in one refold, as `S-TAB` folds an Org buffer, then all of them
/// shown in another: each is one take and one put of the tree, so both take well under a
/// second even in a debug build, and the display lines are right after.
#[test]
fn a_hundred_thousand_folds_come_and_go_in_one_batch_each() {
    let count = 100_000;
    let text = "* h\nbody\n".repeat(count);
    let mut doc = Doc::new(&text);
    let folds: Vec<Range<usize>> = (0..count).map(|i| i * 9 + 3..i * 9 + 8).collect();
    let started = std::time::Instant::now();
    assert!(doc.map.refold(0..text.len(), &|_| false, &folds, " ▼"));
    let snapshot = doc.map.snapshot();
    assert_eq!(snapshot.folds.line_count(&snapshot.tab_map), count + 1);
    assert_eq!(
        snapshot.folds.line_start(50_000, &snapshot.tab_map),
        50_000 * 9
    );
    assert!(doc.map.refold(0..text.len(), &|_| false, &[], " ▼"));
    let snapshot = doc.map.snapshot();
    assert_eq!(snapshot.folds.line_count(&snapshot.tab_map), 2 * count + 1);
    assert!(started.elapsed() < std::time::Duration::from_secs(2));
}
