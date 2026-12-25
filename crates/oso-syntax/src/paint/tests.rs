//! Tests of painting: inner over outer, the first pattern on one span, line breaks, cutting
//! and deep nesting (ADR 0111), and a property: a piece is painted as it is in the whole text.
//!
//! Must not depend on: the worker; these call the module directly.

use oso_core::rope::Rope;
use oso_core::syntax::Highlight::{self, Comment, Keyword, String, Type};
use proptest::prelude::*;

use super::{Capture, paint};

fn capture(range: std::ops::Range<usize>, pattern: usize, class: Highlight) -> Capture {
    Capture {
        range,
        layer: 0,
        pattern,
        class: Some(class),
    }
}

#[test]
fn a_plain_capture_leaves_a_part_of_a_wider_one_plain() {
    let mut plain = capture(2..8, 1, Highlight::String);
    plain.class = None;
    let captures = vec![
        capture(0..10, 0, Highlight::String),
        plain,
        capture(3..5, 2, Highlight::Function),
    ];
    assert_eq!(
        paint(&Rope::from("0123456789"), 0..10, captures),
        [
            (2, Some(Highlight::String)),
            (1, None),
            (2, Some(Highlight::Function)),
            (3, None),
            (2, Some(Highlight::String)),
        ]
    );
}

#[test]
fn an_inner_capture_paints_over_an_outer_one() {
    let text = Rope::from("aaaaaaaaaa");
    let runs = paint(
        &text,
        0..10,
        vec![capture(0..10, 1, Comment), capture(3..5, 0, Keyword)],
    );
    assert_eq!(
        runs,
        [(3, Some(Comment)), (2, Some(Keyword)), (5, Some(Comment))]
    );
}

#[test]
fn of_the_same_span_the_first_pattern_wins() {
    let text = Rope::from("FOO");
    let first = paint(
        &text,
        0..3,
        vec![capture(0..3, 1, Type), capture(0..3, 0, Keyword)],
    );
    assert_eq!(first, [(3, Some(Keyword))]);
    let swapped = paint(
        &text,
        0..3,
        vec![capture(0..3, 0, Type), capture(0..3, 1, Keyword)],
    );
    assert_eq!(swapped, [(3, Some(Type))]);
}

#[test]
fn of_the_same_span_an_injected_grammar_wins() {
    let text = Rope::from("abc");
    let mut inner = capture(0..3, 5, String);
    inner.layer = 1;
    let runs = paint(&text, 0..3, vec![inner, capture(0..3, 0, Keyword)]);
    assert_eq!(runs, [(3, Some(String))]);
}

#[test]
fn line_breaks_stay_plain() {
    let text = Rope::from("/* a\nb\n\nc */\n");
    let runs = paint(&text, 0..text.len(), vec![capture(0..12, 0, Comment)]);
    assert_eq!(
        runs,
        [
            (4, Some(Comment)),
            (1, None),
            (1, Some(Comment)),
            (2, None),
            (4, Some(Comment)),
            (1, None),
        ]
    );
}

#[test]
fn line_breaks_stay_plain_across_chunks() {
    let line = "x".repeat(700);
    let text = Rope::from(format!("{line}\n{line}\n{line}").as_str());
    let runs = paint(
        &text,
        0..text.len(),
        vec![capture(0..text.len(), 0, String)],
    );
    assert_eq!(
        runs,
        [
            (700, Some(String)),
            (1, None),
            (700, Some(String)),
            (1, None),
            (700, Some(String)),
        ]
    );
}

#[test]
fn captures_are_cut_to_the_piece() {
    let text = Rope::from("0123456789");
    let runs = paint(
        &text,
        4..8,
        vec![capture(0..5, 0, Comment), capture(7..20, 0, String)],
    );
    assert_eq!(runs, [(1, Some(Comment)), (2, None), (1, Some(String))]);
}

/// Which of two nested captures is the inner one is told by their own spans, whatever is left of
/// them in the piece: all of it, or the same end of it.
#[test]
fn an_inner_capture_paints_over_an_outer_one_cut_to_the_same_span() {
    let text = Rope::from("aaaaaaaaaa");
    let captures = [capture(0..10, 0, Keyword), capture(2..9, 1, String)];
    for piece in [3..6, 5..9, 2..4] {
        let len = piece.len();
        for captures in [captures.to_vec(), captures.iter().rev().cloned().collect()] {
            let runs = paint(&text, piece.clone(), captures);
            assert_eq!(runs, [(len, Some(String))], "{piece:?}");
        }
    }
}

#[test]
fn deep_nesting_paints_in_one_sweep() {
    let depth = 100_000;
    let text = Rope::from("(".repeat(2 * depth).as_str());
    let captures = (0..depth)
        .map(|level| capture(level..2 * depth - level, 0, [Type, Keyword][level % 2]))
        .collect();
    let runs = paint(&text, 0..2 * depth, captures);
    assert_eq!(runs.len(), 2 * depth - 1);
    assert_eq!(runs.iter().map(|(len, _)| len).sum::<usize>(), 2 * depth);
}

/// What each byte is, from runs.
fn bytes(runs: Vec<super::Run>) -> Vec<Option<Highlight>> {
    (runs.into_iter())
        .flat_map(|(len, class)| std::iter::repeat_n(class, len))
        .collect()
}

/// Of `spans`, those that nest in or stay apart from each one before them, as a tree's nodes do;
/// each captured by a pattern, which gives its class.
fn nested(spans: Vec<(usize, usize, usize)>) -> Vec<Capture> {
    let mut captures: Vec<Capture> = Vec::new();
    for (start, len, pattern) in spans {
        let (range, class) = (
            start..(start + len).min(TEXT.len()),
            [Comment, Keyword, String, Type][pattern],
        );
        let fits = captures.iter().all(|Capture { range: other, .. }| {
            let apart = range.end <= other.start || other.end <= range.start;
            let inside = other.start <= range.start && range.end <= other.end;
            apart || inside || (range.start <= other.start && other.end <= range.end)
        });
        if fits {
            captures.push(capture(range, pattern, class));
        }
    }
    captures
}

const TEXT: &str = "ab cd\nefgh\n\nij kl mn\nop";

proptest! {
    /// Which piece a line is painted in, as after an edit or as a window shows it first, changes
    /// nothing in its highlights.
    #[test]
    fn a_piece_is_painted_as_it_is_in_the_whole(
        spans in prop::collection::vec((0..TEXT.len(), 1..=TEXT.len(), 0usize..4), 1..12),
        start in 0..TEXT.len(),
        len in 1..=TEXT.len(),
    ) {
        let text = Rope::from(TEXT);
        let captures = nested(spans);
        let piece = start..(start + len).min(TEXT.len());
        let whole = bytes(paint(&text, 0..TEXT.len(), captures.clone()));
        let alone = bytes(paint(&text, piece.clone(), captures));
        prop_assert_eq!(&alone[..], &whole[piece]);
    }
}
