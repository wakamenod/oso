//! Tests of rows over inlay hints (ADR 0369): a hint keeps to the text after it, a row that starts
//! on one starts at its anchor and on its first cell, and a change of the hints or an edit beside
//! them spliced into old rows gives the rows a wrap from scratch gives.
//!
//! Must not depend on: windows or the renderer.

use proptest::prelude::*;

use super::*;
use crate::display_map::hint_map::tests::hint;
use crate::display_map::{CellKind, DisplayMap, EditKind, Hint, TabWidth};
use crate::rope::{Rope, RopeEdit};
use std::ops::Range;

/// Every row's start, line, column and whether it continues.
fn shape(wrap: &WrapSnapshot, display: &DisplaySnapshot) -> Vec<(usize, usize, usize, bool)> {
    (0..wrap.row_count())
        .map(|index| {
            let row = wrap.row(display, index);
            (row.start, row.line, row.column, row.continues)
        })
        .collect()
}

/// What each row shows of `text` with `hints`, at `width` cells and the mark's.
fn rows(text: &str, hints: &[(usize, &str)], width: usize) -> Vec<String> {
    let mut map = DisplayMap::new(&Rope::from(text), TabWidth::new(4));
    let hints: Vec<Hint> = hints.iter().map(|(at, text)| hint(*at, text)).collect();
    map.set_hints(0..usize::MAX, &hints);
    let display = map.drawn();
    let wrap = WrapSnapshot::new(&display, width + 1);
    (0..wrap.row_count())
        .map(|index| shown(&wrap, &display, index))
        .collect()
}

/// What row `index` shows: the clusters from its column to the next row's.
fn shown(wrap: &WrapSnapshot, display: &DisplaySnapshot, index: usize) -> String {
    let row = wrap.row(display, index);
    let next = (row.continues).then(|| wrap.row(display, index + 1).column);
    display
        .clusters(DisplayPoint::new(row.line, row.column))
        .take_while(|cluster| next.is_none_or(|next| cluster.column < next))
        .map(|cluster| cluster.text)
        .collect()
}

#[test]
fn a_word_goes_down_with_the_hint_before_or_after_it() {
    // At 10 cells the row's edge is just after the hint, and at 9 in it.
    let long = |width| rows("let f(one)", &[(6, "name_x: ")], width);
    assert_eq!(long(10), ["let ", "f(", "name_x: on", "e)"]);
    assert_eq!(long(9), ["let ", "f(", "name_x: o", "ne)"]);
    // The type goes down with the name before it.
    assert_eq!(
        rows("aaaa let abc = 1", &[(12, ": Type")], 14)[1],
        "abc: Type = 1"
    );
}

#[test]
fn a_row_breaks_before_a_hint_after_a_space_or_cjk() {
    assert_eq!(rows("f(aaaa, b)", &[(8, "x: ")], 11), ["f(aaaa, ", "x: b)"]);
    assert_eq!(
        rows("日本語日本x", &[(15, "ab")], 11),
        ["日本語日本", "abx"]
    );
}

#[test]
fn a_hint_wider_than_a_row_breaks_inside() {
    assert_eq!(
        rows("ab cd", &[(3, "0123456789xyz")], 9),
        ["ab ", "012345678", "9xyzcd"]
    );
    // One that fits, before text that does not fit beside it.
    assert_eq!(
        rows("ab 日", &[(3, "012345678")], 9),
        ["ab ", "012345678", "日"]
    );
}

#[test]
fn a_row_that_starts_on_a_hint_starts_at_its_anchor_and_holds_it() {
    let mut map = DisplayMap::new(&Rope::from("f(aaaa, b)"), TabWidth::new(4));
    map.set_hints(0..1, &[hint(8, "x: ")]);
    let display = map.drawn();
    let wrap = WrapSnapshot::new(&display, 12);
    assert_eq!(shape(&wrap, &display), [(0, 0, 0, true), (8, 0, 8, false)]);
    assert_eq!(wrap.row_of(&display, 8), 1);
    assert_eq!(display.offset_to_display_point(8).column, 11);
}

/// The bytes of buffer lines `lines` of `rope`, as a no-byte edit for the windows to wrap again.
fn lines_edit(rope: &Rope, lines: &Range<usize>) -> RopeEdit {
    let start = rope.line_start(lines.start.min(rope.line_count() - 1));
    let end = if lines.end < rope.line_count() {
        rope.line_start(lines.end)
    } else {
        rope.len()
    };
    RopeEdit {
        old: start..end,
        new: start..end,
    }
}

type Op = (usize, usize, usize, Vec<(usize, usize)>, String, usize);

fn ops() -> impl Strategy<Value = Vec<Op>> {
    prop::collection::vec(
        (
            0..5usize,
            any::<usize>(),
            0..3usize,
            prop::collection::vec((any::<usize>(), any::<usize>()), 0..5),
            "[ab \n]{0,4}",
            0..60usize,
        ),
        1..8,
    )
}

const TEXTS: [&str; 6] = [
    ": T",
    "ab: ",
    "日",
    " x ",
    "a long hint ",
    "0123456789012345",
];

/// Does `op` to `map` and `rope`, and says what a window wraps again; `None` if nothing changed.
fn apply(map: &mut DisplayMap, rope: &mut Rope, text: &mut String, op: &Op) -> Option<RopeEdit> {
    let (kind, at, lines, places, insert, _) = op;
    let first = at % rope.line_count();
    let range = first..first + 1 + lines;
    let changed = match kind {
        0 | 1 => {
            let start = text.floor_char_boundary(at % (rope.len() + 1));
            let end = text.floor_char_boundary(start + lines);
            text.replace_range(start..end, insert);
            let edit = rope.replace(start..end, insert);
            map.sync_replaced(rope, &edit, start..end, insert.len(), EditKind::Spliced);
            return Some(edit);
        }
        2 => map.show_hints(range.clone(), places.len() % 2 == 0),
        _ => {
            let start = rope.line_start(first);
            let hints: Vec<Hint> = places
                .iter()
                .map(|(at, pick)| {
                    let at = text.floor_char_boundary(start + at % 40);
                    hint(at, TEXTS[pick % TEXTS.len()])
                })
                .collect();
            map.set_hints(range.clone(), &hints)
        }
    };
    changed.then(|| lines_edit(rope, &range))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn rows_over_hints_leave_out_nothing_and_break_beside_one_only_where_they_must(
        text in "[ab \t\n日。(]{0,60}",
        places in prop::collection::vec((any::<usize>(), any::<usize>()), 0..8),
        columns in 10usize..24,
    ) {
        let mut map = DisplayMap::new(&Rope::from(text.as_str()), TabWidth::new(4));
        let hints: Vec<Hint> = places
            .iter()
            .map(|(at, pick)| {
                let at = text.floor_char_boundary(at % (text.len() + 1));
                hint(at, TEXTS[pick % TEXTS.len()])
            })
            .collect();
        map.set_hints(0..usize::MAX, &hints);
        let display = map.drawn();
        let wrap = WrapSnapshot::new(&display, columns);
        prop_assert_eq!(shape(&wrap, &display), shape(&WrapSnapshot::scanned(&display, columns), &display));
        for index in 0..wrap.row_count() {
            let row = wrap.row(&display, index);
            let clusters: Vec<_> = display
                .clusters(DisplayPoint::new(row.line, row.column))
                .collect();
            if row.column == 0 {
                prop_assert!(index == 0 || !wrap.row(&display, index - 1).continues);
            } else {
                // On a cluster's first cell, at that cluster's offset.
                prop_assert_eq!(clusters[0].column, row.column);
                prop_assert_eq!(clusters[0].offset, row.start);
            }
            if !row.continues {
                continue;
            }
            let next = wrap.row(&display, index + 1);
            let held: Vec<_> = clusters
                .iter()
                .take_while(|cluster| cluster.column < next.column)
                .collect();
            prop_assert!(!held.is_empty());
            // It ends in a hint or just after one only if it starts on that hint.
            if held.last().unwrap().kind == CellKind::Hint {
                let anchor = held.last().unwrap().offset;
                let one = |cluster: &&crate::display_map::DisplayCluster<'_>| {
                    cluster.kind == CellKind::Hint && cluster.offset == anchor
                };
                prop_assert!(held.iter().all(one));
            }
        }
        // Each offset's row holds its column.
        for (offset, _) in text.char_indices() {
            let row = wrap.row(&display, wrap.row_of(&display, offset));
            let point = display.offset_to_display_point(offset);
            prop_assert_eq!(point.row, row.line);
            prop_assert!(row.column <= point.column);
        }
    }

    #[test]
    fn hint_changes_and_edits_rewrap_as_a_wrap_from_scratch(
        text in "[ab \t\n日。(]{0,60}",
        ops in ops(),
        columns in 10usize..24,
    ) {
        let mut text = text;
        let mut rope = Rope::from(text.as_str());
        let mut map = DisplayMap::new(&rope, TabWidth::new(4));
        let mut wrap = WrapSnapshot::new(&map.drawn(), columns);
        for op in ops {
            let before = map.drawn();
            let Some(edit) = apply(&mut map, &mut rope, &mut text, &op) else {
                continue;
            };
            let after = map.drawn();
            wrap = wrap.edited(&before, &after, &edit);
            let fresh = WrapSnapshot::new(&after, columns);
            prop_assert_eq!(shape(&wrap, &after), shape(&fresh, &after));
            prop_assert_eq!(wrap.tree.summary(), fresh.tree.summary());
        }
    }

    /// With any budget, what a change leaves stale rewraps to a wrap from scratch, and rows
    /// wrapped near the view again stay as they are.
    #[test]
    fn hint_changes_past_their_budget_settle_to_a_wrap_from_scratch(
        text in "[ab \t\n日。(]{0,60}",
        ops in ops(),
        rows in 0..12usize,
        columns in 10usize..24,
    ) {
        let mut text = text;
        let mut rope = Rope::from(text.as_str());
        let mut map = DisplayMap::new(&rope, TabWidth::new(4));
        let mut wrap = WrapSnapshot::new(&map.drawn(), columns);
        for op in ops {
            let before = map.drawn();
            let Some(edit) = apply(&mut map, &mut rope, &mut text, &op) else {
                continue;
            };
            let after = map.drawn();
            let (edited, stale) = wrap.edited_within(&before, &after, &edit, &mut { op.5 });
            prop_assert_eq!(edited.tree.summary().bytes, text.len());
            let fresh = shape(&WrapSnapshot::new(&after, columns), &after);
            wrap = match stale {
                Some(stale) => edited.rewrapped_unless(&after, stale, &|| false).unwrap().0,
                None => edited,
            };
            prop_assert_eq!(shape(&wrap, &after), fresh.clone());
            let mut near = WrapMap::new(&after, columns).detached();
            near.realize(&after, 0, rows);
            prop_assert_eq!(shape(near.snapshot(), &after), fresh);
        }
    }
}
