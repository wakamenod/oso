//! Tests of finding a line's place again (ADR 0368).
//!
//! Must not depend on: the editor's state.

use super::*;

/// Where line `line`, from 1, of `before`, to read `typed`, stands in `now`.
fn found(before: &str, line: usize, typed: &str, now: &str) -> Placed {
    all(before, &[(line, typed)], now)[0]
}

fn all(before: &str, lines: &[(usize, &str)], now: &str) -> Vec<Placed> {
    let (before, now) = (Rope::from(before), Rope::from(now));
    let hasher = LineHasher::default();
    let sought: Vec<Sought<'_>> = (lines.iter())
        .map(|&(line, typed)| Sought {
            line,
            found: line_text(&before, line - 1).into(),
            typed: typed.into(),
            near: neighbours(&before, &hasher, line - 1),
        })
        .collect();
    places(&now, &hasher, false, &sought)
}

#[test]
fn a_line_is_found_by_the_lines_around_it_wherever_it_went() {
    let before = "a\nneedle\nb\nneedle\nc\n";
    assert_eq!(found(before, 2, "x", before), Placed::At(1));
    assert_eq!(found(before, 4, "x", before), Placed::At(3));
    let moved = "new\nnew\na\nneedle\nb\nneedle\nc\n";
    assert_eq!(found(before, 2, "x", moved), Placed::At(3));
}

#[test]
fn the_same_text_at_the_same_number_is_not_enough() {
    let before = "a\nneedle\nb\n";
    assert_eq!(found(before, 2, "x", "a\nneedle\nc\n"), Placed::Changed);
    assert_eq!(found(before, 2, "x", "z\nneedle\nb\n"), Placed::Changed);
    assert_eq!(found(before, 2, "x", "a\nneedles\nb\n"), Placed::Changed);
    assert_eq!(found(before, 2, "x", ""), Placed::Changed);
}

#[test]
fn what_stands_twice_is_refused_and_so_are_two_lines_at_one_place() {
    let before = "a\nneedle\nb\n";
    let twice = "a\nneedle\nb\na\nneedle\nb\n";
    assert_eq!(found(before, 2, "x", twice), Placed::Twice);
    // One of two alike went: which of the two is left cannot be told.
    assert_eq!(
        all(twice, &[(2, "x"), (5, "y")], before),
        [Placed::Twice; 2]
    );
}

#[test]
fn a_line_that_reads_as_typed_is_done() {
    let before = "a\nneedle\nb\n";
    assert_eq!(found(before, 2, "x", "0\na\nx\nb\n"), Placed::Done);
    // Where it was found still stands, that is the place.
    let both = "a\nneedle\nb\na\nx\nb\n";
    assert_eq!(found(before, 2, "x", both), Placed::At(1));
}

#[test]
fn the_first_and_the_last_line_have_no_neighbour_there() {
    assert_eq!(found("needle\nb", 1, "x", "needle\nb"), Placed::At(0));
    assert_eq!(found("needle\nb", 1, "x", "0\nneedle\nb"), Placed::Changed);
    assert_eq!(found("a\nneedle", 2, "x", "a\nneedle\n0"), Placed::Changed);
    assert_eq!(found("needle", 1, "x", "needle"), Placed::At(0));
    // A line break added at the end, as a save adds one, or taken away.
    assert_eq!(found("a\nneedle", 2, "x", "a\nneedle\n"), Placed::At(1));
    assert_eq!(found("a\nneedle\n", 2, "x", "a\nneedle"), Placed::At(1));
    // An empty line that is there counts.
    assert_eq!(
        found("a\nneedle\n", 2, "x", "a\nneedle\n\n"),
        Placed::Changed
    );
    assert_eq!(
        found("a\nneedle\n\n", 2, "x", "a\nneedle\n\n"),
        Placed::At(1)
    );
}

#[test]
fn line_ends_do_not_count() {
    let (unix, dos) = ("a\nneedle\nb\n", "a\r\nneedle\r\nb\r\n");
    assert_eq!(found(unix, 2, "x", dos), Placed::At(1));
    assert_eq!(found(dos, 2, "x", unix), Placed::At(1));
}

#[test]
fn the_text_the_search_read_goes_by_number() {
    let text = Rope::from("a\nneedle\nb\na\nneedle\nb\n");
    let hasher = LineHasher::default();
    let sought = |line, found: &'static str| Sought {
        line,
        found: found.into(),
        typed: "x".into(),
        near: Neighbours::default(),
    };
    let lines = [
        sought(5, "needle"),
        sought(4, "needle"),
        sought(99, "needle"),
        sought(0, "a"),
    ];
    let found = places(&text, &hasher, true, &lines);
    assert_eq!(
        found,
        [
            Placed::At(4),
            Placed::Changed,
            Placed::Changed,
            Placed::Changed
        ]
    );
}
