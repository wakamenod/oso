//! A message's toast in its box: its room, its place in pixels and the grid it falls back to
//! (ADR 0301, as amended).
//!
//! Must not depend on: key presses or commands; these place a toast in an anchor.

use oso_core::frame::CellRect;

use super::super::place::{Room, Sizes};
use super::super::{Toast, Width};
use super::{ANCHOR, rows};

/// Cells of 10 x 20 pixels, a scaled line's 12 x 24, and points of a pixel and a quarter.
const SIZES: Sizes = Sizes {
    cell: [10, 20],
    scaled: [12, 24],
    inside: 13,
    off: 14,
};

fn boxed(anchor: CellRect, text: &str, cursor: Option<CellRect>) -> Toast {
    Toast::placed(anchor, (text, 0, Width::Half), cursor, Some(SIZES)).expect("room for it")
}

/// A message's box has its room in points around larger text, and covers every cell it is in
/// (ADR 0301, as amended).
#[test]
fn a_message_is_in_a_box_in_from_its_anchors_edges() {
    let toast = boxed(ANCHOR, "Saved a.txt", None);
    let at = toast.boxed.expect("a box");
    // 11 cells of 12 pixels and 13 at each side, 14 from the anchor's right, 800, and top, 20.
    assert_eq!(at.panel, [800 - 14 - 158, 20 + 14, 158, 50]);
    assert_eq!(at.text, [628 + 13, 34 + 13, 132, 24]);
    let covered = CellRect {
        row: 1,
        column: 62,
        rows: 4,
        columns: 17,
    };
    assert_eq!(toast.outer, covered);
    assert_eq!(toast.inner, covered);
}

#[test]
fn a_box_goes_to_the_bottom_while_the_cursor_is_in_a_cell_it_covers() {
    let cursor = |row| CellRect {
        row,
        column: 62,
        rows: 1,
        columns: 1,
    };
    // The anchor ends at 420 pixels.
    for row in [1, 4] {
        let toast = boxed(ANCHOR, "Saved a.txt", Some(cursor(row)));
        let [_, y, _, height] = toast.boxed.unwrap().panel;
        assert_eq!(y + height, 420 - 14, "the cursor on row {row}");
        assert_eq!(toast.outer.row + toast.outer.rows, 21);
    }
    let toast = boxed(ANCHOR, "Saved a.txt", Some(cursor(5)));
    assert_eq!(toast.outer.row, 1, "a row below it");
}

/// The shares of its anchor's width are in its points, so its rows hold fewer, larger cells.
#[test]
fn a_boxs_text_wraps_in_larger_cells() {
    let text = "one two three four five six seven eight nine ten eleven";
    let toast = boxed(ANCHOR, text, None);
    // Half of 800 pixels less 26, in cells of 12.
    assert_eq!(Room::in_box(ANCHOR, SIZES).half, 31);
    assert_eq!(
        rows(&toast, text),
        [
            "one two three four five six ",
            "seven eight nine ten eleven"
        ]
    );
    assert_eq!(toast.boxed.unwrap().panel[3], 2 * 24 + 26);
    let narrow = CellRect {
        columns: 40,
        ..ANCHOR
    };
    let [_, _, width, _] = boxed(narrow, text, None).boxed.unwrap().panel;
    assert!(width <= 300, "no wider than 30 of today's cells: {width}");
}

#[test]
fn an_anchor_too_low_for_the_box_has_the_toast_on_the_grid() {
    // Two rows of 24, 26 of room and 28 off the edges: 102 pixels.
    for (rows, in_box) in [(1, false), (5, false), (6, true)] {
        let anchor = CellRect { rows, ..ANCHOR };
        let toast = boxed(anchor, "Saved a.txt", None);
        assert_eq!(toast.boxed.is_some(), in_box, "{rows} rows");
        assert!(toast.outer.row + toast.outer.rows <= anchor.row + anchor.rows);
    }
}
