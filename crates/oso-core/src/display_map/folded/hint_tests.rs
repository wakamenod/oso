//! Tests of the walk over hints (ADR 0369), runs that hide nothing, against the model the folds
//! and conceals are tested against: beside each of them, at both ends of a line and of the
//! buffer, before tabs and after edits.
//!
//! Must not depend on: the editor or a window.

use std::ops::Range;

use proptest::prelude::*;

use super::tests::check;
use crate::display_map::hint_map::tests::hint;
use crate::display_map::{
    Bias, CellKind, DisplayMap, DisplayPoint, DisplaySnapshot, EditKind, Hint, TabWidth,
};
use crate::rope::Rope;

fn row(snapshot: &DisplaySnapshot, line: usize) -> String {
    let clusters = snapshot.clusters(DisplayPoint::new(line, 0));
    clusters.map(|cluster| cluster.text).collect()
}

#[test]
fn an_offset_is_after_the_hint_there_and_a_column_on_the_hint_is_that_offset() {
    let text = "f(a, 日)\n";
    let mut map = DisplayMap::new(&Rope::from(text), TabWidth::default());
    map.set_hints(0..1, &[hint(2, "x: "), hint(5, "日: ")]);
    let drawn = map.drawn();
    assert_eq!(row(&drawn, 0), "f(x: a, 日: 日)");
    assert_eq!(drawn.offset_to_display_point(2), DisplayPoint::new(0, 5));
    assert_eq!(drawn.offset_to_display_point(5), DisplayPoint::new(0, 12));
    assert_eq!(drawn.row_cells(0), 15);
    for column in 2..6 {
        for bias in [Bias::Left, Bias::Right] {
            let point = DisplayPoint::new(0, column);
            assert_eq!(drawn.display_point_to_offset(point, bias), 2);
        }
    }
    let kinds: Vec<CellKind> = drawn
        .clusters(DisplayPoint::new(0, 0))
        .map(|cluster| cluster.kind)
        .collect();
    assert_eq!(
        kinds[1..6],
        [
            CellKind::Text,
            CellKind::Hint,
            CellKind::Hint,
            CellKind::Hint,
            CellKind::Text,
        ]
    );
    check(text, &drawn).unwrap();
}

#[test]
fn a_hint_at_a_lines_end_shows_and_one_at_its_start_does_not() {
    let text = "a\n\nb";
    let mut map = DisplayMap::new(&Rope::from(text), TabWidth::default());
    let hints = [0, 1, 2, 3, 4].map(|at| hint(at, "<>"));
    map.set_hints(0..3, &hints);
    let drawn = map.drawn();
    assert_eq!(row(&drawn, 0), "a<>");
    assert_eq!(row(&drawn, 1), "");
    assert_eq!(row(&drawn, 2), "b<>");
    assert_eq!(drawn.max_point(), DisplayPoint::new(2, 3));
    check(text, &drawn).unwrap();

    let mut empty = DisplayMap::new(&Rope::from(""), TabWidth::default());
    empty.set_hints(0..1, &[hint(0, "x")]);
    assert_eq!(row(&empty.drawn(), 0), "");
    check("", &empty.drawn()).unwrap();
}

#[test]
fn a_tab_after_a_hint_goes_to_the_next_stop_of_what_shows() {
    let text = "ab\tc";
    let mut map = DisplayMap::new(&Rope::from(text), TabWidth::default());
    map.set_hints(0..1, &[hint(1, "1234567")]);
    let drawn = map.drawn();
    // `b` ends at column 9, so the tab goes to 16.
    assert_eq!(drawn.offset_to_display_point(3), DisplayPoint::new(0, 16));
    check(text, &drawn).unwrap();
}

#[test]
fn a_fold_hides_the_hints_inside_it_and_not_those_at_its_ends() {
    let text = "* A\nbody\nmore x\n";
    let mut map = DisplayMap::new(&Rope::from(text), TabWidth::default());
    map.set_hints(
        0..3,
        &[hint(3, "1"), hint(6, "2"), hint(13, "3"), hint(14, "4")],
    );
    map.fold(3..13, "…");
    let drawn = map.drawn();
    assert_eq!(row(&drawn, 0), "* A1…3 4x");
    check(text, &drawn).unwrap();
}

/// The starts of `text`'s characters and its end.
fn bounds(text: &str) -> Vec<usize> {
    let starts = text.char_indices().map(|(at, _)| at);
    starts.chain([text.len()]).collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn answers_as_the_model_with_folds_conceals_hints_and_edits(
        text in "[ab\t\n日]{0,30}",
        ops in prop::collection::vec(
            (
                0..8usize,
                any::<usize>(),
                any::<usize>(),
                0..4usize,
                prop::collection::vec((any::<usize>(), any::<usize>()), 0..6),
            ),
            0..10,
        ),
    ) {
        let mut text = text;
        let mut rope = Rope::from(text.as_str());
        let mut map = DisplayMap::new(&rope, TabWidth::new(4));
        for (op, a, b, pick, pairs) in ops {
            let at = bounds(&text);
            let (x, y) = (at[a % at.len()], at[b % at.len()]);
            let range = x.min(y)..x.max(y);
            let first = a % rope.line_count();
            let lines = first..first + 1 + pick;
            match op {
                0 => {
                    map.fold(range, ["…", " ▼", "日x", ""][pick]);
                }
                1 => {
                    map.unfold(range);
                }
                2 => {
                    let hidden: Vec<Range<usize>> = pairs
                        .iter()
                        .map(|(x, y)| (at[x % at.len()], at[y % at.len()]))
                        .map(|(x, y)| x.min(y)..x.max(y))
                        .collect();
                    map.conceal(lines, &hidden);
                }
                3 => {
                    map.show_hints(lines, b % 2 == 0);
                }
                4 => {
                    let inserted = ["", "a", "\n", "日\t"][pick];
                    text.replace_range(range.clone(), inserted);
                    let edit = rope.replace(range.clone(), inserted);
                    map.sync_replaced(&rope, &edit, range, inserted.len(), EditKind::Spliced);
                }
                _ => {
                    let hints: Vec<Hint> = pairs
                        .iter()
                        .map(|(x, y)| hint(at[x % at.len()], [":", ": T", "日", "a日 "][y % 4]))
                        .collect();
                    map.set_hints(lines, &hints);
                }
            }
        }
        check(&text, &map.drawn())?;
        // The text's view has none of them.
        check(&text, &map.snapshot())?;
        prop_assert_eq!(map.drawn().row_count(), map.snapshot().row_count());
        // Asked for one after another, places are where each is by itself, also going back.
        for display in [map.drawn(), map.snapshot()] {
            let mut points = crate::display_map::Points::new(&display);
            let back = bounds(&text).into_iter().rev().step_by(3);
            for (k, at) in bounds(&text).into_iter().chain(back).enumerate() {
                for end in [k % 2 == 0, k % 3 == 0] {
                    let alone = match end {
                        true => display.offset_to_end_point(at),
                        false => display.offset_to_display_point(at),
                    };
                    prop_assert_eq!(points.of(at, end), alone);
                }
            }
        }
    }
}
