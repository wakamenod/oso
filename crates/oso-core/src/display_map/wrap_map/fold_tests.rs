//! Tests of rows over folds (ADR 0229, 7): a placeholder breaks after its space as Emacs's
//! ellipsis does, its space never hangs, a row that starts inside it keeps its column, and a
//! fold change spliced into old rows gives the rows a wrap from scratch gives.
//!
//! Must not depend on: windows or the renderer.

use proptest::prelude::*;

use super::*;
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

fn folded(text: &str, folds: &[(Range<usize>, &str)]) -> (Rope, DisplayMap) {
    let rope = Rope::from(text);
    let mut map = DisplayMap::new(&rope, TabWidth::new(4));
    for (range, placeholder) in folds {
        assert!(map.fold(range.clone(), placeholder));
    }
    (rope, map)
}

// `aaaa bbbbb ▼` once `\nbody` is folded: the placeholder's space at column 10, `▼` at 11.
const TEXT: &str = "aaaa bbbbb\nbody\nmore\n";

#[test]
fn only_the_placeholders_last_cell_past_the_edge_goes_on_the_next_row() {
    let (_, map) = folded(TEXT, &[(10..15, " ▼")]);
    let display = map.snapshot();
    // 11 cells and the mark's column: `aaaa bbbbb ` fits, and `▼` goes on, its row at the
    // fold's end but on the placeholder's last cell, as Emacs splits its ellipsis.
    let wrap = WrapSnapshot::new(&display, 12);
    assert_eq!(
        shape(&wrap, &display),
        [
            (0, 0, 0, true),
            (15, 0, 11, false),
            (16, 1, 0, false),
            (21, 2, 0, false)
        ]
    );
    assert_eq!(
        wrap.row_of(&display, 15),
        1,
        "point at the fold's end goes with `▼`"
    );
    assert_eq!(
        wrap.row_of(&display, 12),
        0,
        "hidden bytes go with the first row"
    );
}

#[test]
fn a_placeholders_space_never_hangs_and_the_word_before_goes_down() {
    let (_, map) = folded(TEXT, &[(10..15, " ▼")]);
    let display = map.snapshot();
    // 10 cells: the placeholder's space would hang in the mark's column, as a text space
    // does; it does not, and `bbbbb` goes down with it, as in Emacs.
    let wrap = WrapSnapshot::new(&display, 11);
    assert_eq!(
        shape(&wrap, &display),
        [
            (0, 0, 0, true),
            (5, 0, 5, false),
            (16, 1, 0, false),
            (21, 2, 0, false)
        ]
    );
}

#[test]
fn a_fold_change_rewraps_the_rows_it_changed() {
    let (rope, mut map) = folded(TEXT, &[]);
    let before = map.snapshot();
    let wrap = WrapSnapshot::new(&before, 12);
    assert!(map.fold(10..15, " ▼"));
    let after = map.snapshot();
    let edit = RopeEdit {
        old: 10..15,
        new: 10..15,
    };
    let edited = wrap.edited(&before, &after, &edit);
    assert_eq!(
        shape(&edited, &after),
        shape(&WrapSnapshot::new(&after, 12), &after)
    );
    assert_eq!(rope.len(), TEXT.len());
}

/// What the editor splices for a fold change asked over `range`: the range and every fold
/// it met before or meets now.
fn changed(before: &DisplaySnapshot, after: &DisplaySnapshot, range: Range<usize>) -> RopeEdit {
    let len = after.len();
    let met = range.start.min(len)..range.end.max(range.start + 1).min(len);
    let mut changed = range.start.min(len)..range.end.min(len);
    for fold in before.folds_in(met.clone()).chain(after.folds_in(met)) {
        changed.start = changed.start.min(fold.range.start);
        changed.end = changed.end.max(fold.range.end);
    }
    RopeEdit {
        old: changed.clone(),
        new: changed,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn fold_changes_rewrap_as_a_wrap_from_scratch(
        text in "[ab \n日]{0,60}",
        changes in prop::collection::vec(
            (any::<usize>(), any::<usize>(), 0..4usize, any::<bool>()),
            1..6,
        ),
        columns in 10usize..24,
    ) {
        let rope = Rope::from(text.as_str());
        let mut map = DisplayMap::new(&rope, TabWidth::new(4));
        let bounds: Vec<usize> =
            text.char_indices().map(|(at, _)| at).chain([text.len()]).collect();
        let mut wrap = WrapSnapshot::new(&map.snapshot(), columns);
        for (a, b, placeholder, unfold) in changes {
            let (a, b) = (bounds[a % bounds.len()], bounds[b % bounds.len()]);
            let range = a.min(b)..a.max(b);
            let before = map.snapshot();
            let done = if unfold {
                map.unfold(range.clone())
            } else {
                map.fold(range.clone(), [" ▼", "…", "a b c d e f g", ""][placeholder])
            };
            if !done {
                continue;
            }
            let after = map.snapshot();
            wrap = wrap.edited(&before, &after, &changed(&before, &after, range));
            let fresh = WrapSnapshot::new(&after, columns);
            prop_assert_eq!(shape(&wrap, &after), shape(&fresh, &after));
            // Each row starts on a cluster's first cell, its column the one it shows.
            for index in 0..fresh.row_count() {
                let row = fresh.row(&after, index);
                if let Some(cluster) = after.clusters(DisplayPoint::new(row.line, row.column)).next() {
                    prop_assert!(cluster.column == row.column || row.start == after.len());
                }
            }
        }
    }

    #[test]
    fn edits_under_folds_rewrap_as_a_wrap_from_scratch(
        text in "[ab \n]{1,50}",
        fold in (any::<usize>(), any::<usize>()),
        start in 0usize..60,
        len in 0usize..8,
        insert in "[ab \n]{0,6}",
        columns in 10usize..20,
    ) {
        let mut rope = Rope::from(text.as_str());
        let mut map = DisplayMap::new(&rope, TabWidth::new(4));
        let (a, b) = (fold.0 % (text.len() + 1), fold.1 % (text.len() + 1));
        map.fold(a.min(b)..a.max(b), " ▼");
        let before = map.snapshot();
        let wrap = WrapSnapshot::new(&before, columns);
        let start = start.min(text.len());
        let end = (start + len).min(text.len());
        let edit = rope.replace(start..end, &insert);
        // As a buffer's edit does: the folds follow what it replaced, not the chunks it
        // rebuilt.
        map.sync_replaced(&rope, &edit, start..end, insert.len(), crate::display_map::EditKind::Spliced);
        let after = map.snapshot();
        let edited = wrap.edited(&before, &after, &edit);
        let fresh = WrapSnapshot::new(&after, columns);
        prop_assert_eq!(shape(&edited, &after), shape(&fresh, &after));
        prop_assert_eq!(edited.tree.summary(), fresh.tree.summary());
    }
}
