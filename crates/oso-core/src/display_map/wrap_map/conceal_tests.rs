//! Tests of rows over conceals (ADR 0244): a change of a line's conceals spliced into old rows,
//! and an edit under conceals, give the rows a wrap from scratch gives.
//!
//! Must not depend on: windows or the renderer.

use proptest::prelude::*;

use super::*;
use crate::display_map::fold_map::EditKind;
use crate::display_map::{DisplayMap, TabWidth};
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

/// The bytes of buffer lines `lines` of `rope`, as a no-byte edit for the windows to wrap
/// again.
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

#[test]
fn a_concealed_line_wraps_by_what_shows() {
    // 12 cells as typed, 8 once `[[x][` and `]]` hide: one row of 10 columns.
    let text = "[[x][abcd]]e\n";
    let rope = Rope::from(text);
    let mut map = DisplayMap::new(&rope, TabWidth::new(4));
    let typed = WrapSnapshot::new(&map.snapshot(), 10);
    assert_eq!(typed.row_count(), 3);
    map.conceal(0..1, &[0..5, 9..11]);
    let display = map.snapshot();
    let wrap = WrapSnapshot::new(&display, 10);
    assert_eq!(
        shape(&wrap, &display),
        [(0, 0, 0, false), (13, 1, 0, false)]
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn conceal_changes_and_edits_rewrap_as_a_wrap_from_scratch(
        text in "[ab \t\n日]{0,60}",
        ops in prop::collection::vec(
            (
                any::<bool>(),
                any::<usize>(),
                0..3usize,
                prop::collection::vec((any::<usize>(), 0..6usize), 0..5),
                "[ab \n]{0,4}",
            ),
            1..8,
        ),
        columns in 10usize..24,
    ) {
        let mut text = text;
        let mut rope = Rope::from(text.as_str());
        let mut map = DisplayMap::new(&rope, TabWidth::new(4));
        let mut wrap = WrapSnapshot::new(&map.snapshot(), columns);
        for (edit, at, lines, hidden, insert) in ops {
            let before = map.snapshot();
            let splice = if edit {
                let len = rope.len() + 1;
                let start = text.floor_char_boundary(at % len);
                let end = text.floor_char_boundary(start + lines);
                text.replace_range(start..end, &insert);
                let rope_edit = rope.replace(start..end, &insert);
                map.sync_replaced(&rope, &rope_edit, start..end, insert.len(), EditKind::Spliced);
                rope_edit
            } else {
                let first = at % rope.line_count();
                let range = first..first + 1 + lines;
                let start = rope.line_start(first);
                let hidden: Vec<Range<usize>> = hidden
                    .into_iter()
                    .map(|(from, len)| {
                        let from = text.floor_char_boundary(start + from % 30);
                        from..text.floor_char_boundary(from + len)
                    })
                    .collect();
                if !map.conceal(range.clone(), &hidden) {
                    continue;
                }
                lines_edit(&rope, &range)
            };
            let after = map.snapshot();
            wrap = wrap.edited(&before, &after, &splice);
            let fresh = WrapSnapshot::new(&after, columns);
            prop_assert_eq!(shape(&wrap, &after), shape(&fresh, &after));
            prop_assert_eq!(wrap.tree.summary(), fresh.tree.summary());
        }
    }
}
