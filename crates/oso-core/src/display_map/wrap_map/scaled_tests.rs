//! Tests of the rows of scaled lines (ADR 0246): a level-1 heading's rows, and a title's, wrap at the scaled
//! width, each counted as scaled and as tall as a scaled cell, and rows kept through folds and
//! edits are those a wrap from scratch gives, as a reference made of two uniform wraps says.
//!
//! Must not depend on: windows or the renderer.

use proptest::prelude::*;

use super::fit::Columns;
use super::height_tests::check;
use super::heights::Weights;
use super::*;
use crate::display_map::{DisplayMap, EditKind, TabWidth};
use crate::rope::Rope;

/// A row by its start, line, column, whether it goes on and whether it is scaled.
pub(super) type Shape = (usize, usize, usize, bool, bool);

pub(super) fn shape(wrap: &WrapSnapshot, display: &DisplaySnapshot) -> Vec<Shape> {
    (0..wrap.row_count())
        .map(|index| {
            let row = wrap.row(display, index);
            let scaled = wrap.row_scaled(index);
            (row.start, row.line, row.column, row.continues, scaled)
        })
        .collect()
}

/// The rows of `display` laid out in `columns`: each scaled line's as a uniform wrap at the
/// scaled width lays it out, each other line's at the base width, or none wrapped.
pub(super) fn reference(display: &DisplaySnapshot, columns: Option<Columns>) -> Vec<Shape> {
    let (base, scaled) = match columns {
        Some(columns) if columns.base >= MIN_COLUMNS => (
            WrapSnapshot::new(display, columns.base),
            WrapSnapshot::new(display, columns.scaled.max(MIN_COLUMNS)),
        ),
        _ => (
            WrapSnapshot::unwrapped(display),
            WrapSnapshot::unwrapped(display),
        ),
    };
    let rows = |wrap: &WrapSnapshot, scaled: bool| {
        (0..wrap.row_count())
            .map(|index| wrap.row(display, index))
            .filter(|row| display.line_scaled(row.line) == scaled)
            .map(|row| (row.start, row.line, row.column, row.continues, scaled))
            .collect::<Vec<_>>()
    };
    let mut out = rows(&base, false);
    out.extend(rows(&scaled, true));
    out.sort_unstable();
    out
}

pub(super) fn wrap_of(display: &DisplaySnapshot, columns: Option<Columns>) -> WrapSnapshot {
    match columns {
        Some(columns) => WrapSnapshot::with_fit(display, Fit::new(columns, WrapRule::Words)),
        None => WrapSnapshot::unwrapped(display),
    }
}

fn scaled_map(text: &str) -> (Rope, DisplayMap) {
    let rope = Rope::from(text);
    let mut map = DisplayMap::new(&rope, TabWidth::new(4));
    assert!(map.set_scaled(&rope, Some(crate::display_map::Headings::Org)));
    (rope, map)
}

/// A map of `text` whose lines `titles` its writer named as titles (ADR 0354).
fn titled_map(text: &str, titles: &[usize]) -> (Rope, DisplayMap) {
    let rope = Rope::from(text);
    let mut map = DisplayMap::new(&rope, TabWidth::new(4));
    map.set_titles(&rope, titles.iter().copied());
    (rope, map)
}

#[test]
fn a_title_is_scaled_and_moves_with_its_text() {
    let scaled = |map: &DisplayMap| {
        let display = map.snapshot();
        (0..display.row_count())
            .filter(|line| display.line_scaled(*line))
            .collect::<Vec<_>>()
    };
    // The last line, and one past it, which is left out, as an empty one is.
    let (_, map) = titled_map("a\n\r\n\n", &[1, 2, 3, 9]);
    assert!(!map.snapshot().has_scaled_lines());
    let (mut rope, mut map) = titled_map("a\nTitle\nb\n題", &[3, 1, 9]);
    assert_eq!(scaled(&map), [1, 3]);
    let starts: Vec<_> = map.snapshot().scaled_lines_from(3).collect();
    assert_eq!(starts, [(3, 10)]);
    let edit = |rope: &mut Rope, map: &mut DisplayMap, at: std::ops::Range<usize>, text: &str| {
        let edit = rope.replace(at.clone(), text);
        map.sync_replaced(rope, &edit, at, text.len(), EditKind::Spliced);
    };
    edit(&mut rope, &mut map, 0..0, "new\n");
    assert_eq!(scaled(&map), [2, 4]);
    // Joined to the line above it, it is no line's start.
    edit(&mut rope, &mut map, 5..6, "");
    assert_eq!(scaled(&map), [3]);
    let (mut rope, mut map) = titled_map("a\nTitle\nb", &[1]);
    edit(&mut rope, &mut map, 2..8, "x\n");
    assert!(!map.snapshot().has_scaled_lines(), "it was replaced");
    let _ = rope;
}

#[test]
fn new_titles_take_the_place_of_the_old() {
    let (rope, mut map) = titled_map("a\nb\nc", &[0, 2]);
    assert!(!map.set_titles(&rope, [2, 0].into_iter()), "the same");
    assert!(map.set_titles(&rope, [1].into_iter()));
    let starts: Vec<_> = map.snapshot().scaled_lines_from(0).collect();
    assert_eq!(starts, [(1, 2)]);
    assert!(map.set_titles(&rope, std::iter::empty()));
    assert!(!map.snapshot().has_scaled_lines());
}

#[test]
fn a_level_one_headings_rows_wrap_at_the_scaled_width_and_weigh_a_scaled_row() {
    let (_, map) = scaled_map("* aaaa bbbb cccc\naaaa bbbb cccc\n** aaaa bbbb\n");
    let display = map.snapshot();
    assert!(display.has_scaled_lines());
    assert!(display.line_scaled(0));
    assert!(!display.line_scaled(1), "a body line");
    assert!(!display.line_scaled(2), "a level-2 heading");
    let columns = Columns {
        base: 16,
        scaled: 12,
    };
    let wrap = wrap_of(&display, Some(columns));
    assert_eq!(shape(&wrap, &display), reference(&display, Some(columns)));
    // `* aaaa bbbb ` and `cccc` at 11 cells; the body line whole at 15.
    assert_eq!(
        shape(&wrap, &display)[..3],
        [
            (0, 0, 0, true, true),
            (12, 0, 12, false, true),
            (17, 1, 0, false, false)
        ]
    );
    assert_eq!(wrap.scaled_rows(), 2);
    let weights = Weights {
        row: 10,
        scaled: 12,
    };
    assert_eq!(wrap.top_with(2, weights), 24);
    assert_eq!(wrap.px_count_with(weights), 2 * 12 + 3 * 10);
    check(&wrap, &display, weights).unwrap();
}

#[test]
fn rows_that_do_not_wrap_are_scaled_too() {
    let (_, map) = scaled_map("a\n* b\nc");
    let display = map.snapshot();
    let wrap = WrapSnapshot::unwrapped(&display);
    assert_eq!(wrap.scaled_rows(), 1);
    assert!(wrap.row_scaled(1));
    assert_eq!(
        shape(
            &WrapSnapshot::provisional(&display, Fit::UNWRAPPED),
            &display
        ),
        shape(&wrap, &display),
        "provisional rows that do not wrap are exact at once"
    );
}

#[test]
fn a_folded_heading_stays_scaled() {
    let (_, mut map) = scaled_map("* a\nbody\n* b\n");
    assert!(map.fold(3..8, " ▼"));
    let display = map.snapshot();
    assert!(display.line_scaled(0), "its first line is the heading");
    assert!(display.line_scaled(1));
    assert_eq!(display.scaled_lines_from(0).count(), 2);
}

/// A fold that hides a line break and ends where a fold of a heading's bullet starts joins the
/// heading to the line above: with a command's budget spent, its old scaled row does not stay,
/// though the offset where the folds meet reads as a line's start.
#[test]
fn a_fold_that_joins_a_folded_heading_to_the_line_above_keeps_no_scaled_row_when_spent() {
    let text = "a\n* b\nc";
    let (_, mut map) = scaled_map(text);
    assert!(map.fold(2..3, " ▼"), "the heading's bullet");
    let before = map.snapshot();
    assert!(before.line_scaled(1), "a heading whose bullet is folded");
    let wrap = WrapSnapshot::unwrapped(&before);
    assert!(map.fold(0..2, " ▼"), "the line above and its break");
    let display = map.snapshot();
    assert_eq!(
        display.every_fold().len(),
        2,
        "the folds meet at 2 and stay two"
    );
    assert!(!display.line_scaled(0));
    let edit = crate::rope::RopeEdit {
        old: 0..2,
        new: 0..2,
    };
    let mut budget = 0;
    let (spent, stale) = wrap.edited_within(&before, &display, &edit, &mut budget);
    assert_eq!(spent.scaled_rows(), 0, "{:?}", shape(&spent, &display));
    assert_eq!(
        stale,
        Some(0..6),
        "stale up to the line after the joined one"
    );
    let weights = Weights {
        row: 10,
        scaled: 12,
    };
    check(&spent, &display, weights).unwrap();
    assert_eq!(
        shape(&wrap.edited(&before, &display, &edit), &display),
        reference(&display, None)
    );
}

/// One change to a text or its folds.
#[derive(Clone, Debug)]
enum Change {
    Fold(usize, usize),
    Unfold(usize, usize),
    Edit(usize, usize, String),
}

fn change() -> impl Strategy<Value = Change> {
    prop_oneof![
        (any::<usize>(), any::<usize>()).prop_map(|(a, b)| Change::Fold(a, b)),
        (any::<usize>(), any::<usize>()).prop_map(|(a, b)| Change::Unfold(a, b)),
        (any::<usize>(), 0usize..6, "[*ab \n]{0,5}")
            .prop_map(|(at, len, text)| Change::Edit(at, len, text)),
        (any::<usize>(), 0usize..3, Just("\n* ".to_owned()))
            .prop_map(|(at, len, text)| Change::Edit(at, len, text)),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn scaled_rows_follow_folds_and_edits_as_a_reference(
        text in "(\\* )?[*ab \n日]{0,50}",
        titles in prop::option::of(prop::collection::vec(0usize..8, 0..5)),
        changes in prop::collection::vec(change(), 1..8),
        columns in prop_oneof![
            Just(None),
            (10usize..24, 60usize..100).prop_map(|(base, percent)| Some(Columns {
                base,
                scaled: base * percent / 100,
            })),
        ],
        budget in 0usize..40,
        (row, scaled) in (1usize..30, 0usize..12),
    ) {
        let weights = Weights { row, scaled: row + scaled };
        let mut text = text;
        let (mut rope, mut map) = match &titles {
            Some(titles) => titled_map(&text, titles),
            None => scaled_map(&text),
        };
        let mut wrap = wrap_of(&map.snapshot(), columns);
        prop_assert_eq!(shape(&wrap, &map.snapshot()), reference(&map.snapshot(), columns));
        let mut budgeted = wrap.clone();
        for change in changes {
            let bounds: Vec<usize> =
                text.char_indices().map(|(at, _)| at).chain([text.len()]).collect();
            let at = |n: usize| bounds[n % bounds.len()];
            let before = map.snapshot();
            let edit = match change {
                Change::Fold(a, b) | Change::Unfold(a, b) => {
                    let range = at(a).min(at(b))..at(a).max(at(b));
                    let done = match change {
                        Change::Fold(..) => map.fold(range.clone(), " ▼"),
                        _ => map.unfold(range.clone()),
                    };
                    if !done {
                        continue;
                    }
                    let mut changed = range.clone();
                    let met = range.start..range.end.max(range.start + 1).min(text.len());
                    for fold in before.folds_in(met.clone()).chain(map.snapshot().folds_in(met)) {
                        changed.start = changed.start.min(fold.range.start);
                        changed.end = changed.end.max(fold.range.end);
                    }
                    crate::rope::RopeEdit { old: changed.clone(), new: changed }
                }
                Change::Edit(start, len, insert) => {
                    let start = at(start);
                    let end = bounds
                        .iter()
                        .copied()
                        .find(|&bound| bound >= (start + len).min(text.len()))
                        .unwrap_or(text.len());
                    text.replace_range(start..end, &insert);
                    let edit = rope.replace(start..end, &insert);
                    map.sync_replaced(&rope, &edit, start..end, insert.len(), EditKind::Spliced);
                    edit
                }
            };
            let after = map.snapshot();
            wrap = wrap.edited(&before, &after, &edit);
            let mut left = budget;
            budgeted = budgeted.edited_within(&before, &after, &edit, &mut left).0;
            let fresh = wrap_of(&after, columns);
            let expected = reference(&after, columns);
            prop_assert_eq!(shape(&fresh, &after), expected.clone(), "from scratch");
            prop_assert_eq!(shape(&wrap, &after), expected, "kept through the changes");
            prop_assert_eq!(wrap.tree.summary(), fresh.tree.summary());
            let tops = check(&wrap, &after, weights)?;
            prop_assert_eq!(check(&fresh, &after, weights)?, tops, "pixels kept");
            // Provisional rows wrap nothing, but weigh each scaled line's at once.
            check(&budgeted, &after, weights)?;
        }
    }
}
