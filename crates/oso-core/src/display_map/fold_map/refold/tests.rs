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
/// shown in another, and the display lines are right after: each is one take and one put of the
/// tree. A bound in seconds fails on a loaded runner, so the time is held against folding a fifth
/// as many one at a time in the same run, which the load slows as much. In a debug build the
/// batch takes about as long as that, and 100,000 folded one at a time about seven times as long;
/// the batch counts its faster run of two, the load being in neither as often as in one. A loose
/// bound in seconds is left only for a batch that would hang.
#[test]
fn a_hundred_thousand_folds_come_and_go_in_one_batch_each() {
    use std::time::{Duration, Instant};

    let count = 100_000;
    let text = "* h\nbody\n".repeat(count);
    let folds: Vec<Range<usize>> = (0..count).map(|i| i * 9 + 3..i * 9 + 8).collect();
    let mut doc = Doc::new(&text);
    let mut batch = || {
        let started = Instant::now();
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
        started.elapsed()
    };
    let first = batch();
    let fifth = count / 5;
    let mut one_by_one = Doc::new(&text[..fifth * 9]);
    let started = Instant::now();
    for fold in &folds[..fifth] {
        assert!(one_by_one.map.fold(fold.clone(), " ▼"));
    }
    let baseline = started.elapsed();
    let fastest = first.min(batch());
    assert!(
        fastest < baseline * 3,
        "the batch took {fastest:?}, folding {fifth} one at a time {baseline:?}"
    );
    assert!(
        fastest < Duration::from_secs(10),
        "the batch took {fastest:?}"
    );
}
