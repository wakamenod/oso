//! A message's toast in its box: its room, its place in pixels and the grid it falls back to
//! (ADR 0301, as amended).
//!
//! Must not depend on: key presses or commands; these place a toast in an anchor.

use oso_core::frame::CellRect;

use super::super::Toast;
use super::super::place::{Room, Sizes};
use super::super::width::Width;
use super::{ANCHOR, rows};

/// Cells of 10 x 20 pixels, a scaled line's 12 x 24, and points of a pixel and a quarter.
const SIZES: Sizes = Sizes {
    cell: [10, 20],
    scaled: [12, 24],
    inside: 13,
    off: 14,
    widest: 525,
};

/// The toast in a box, and its rows' text.
fn said(anchor: CellRect, text: &str, cursor: Option<CellRect>) -> (Toast, Vec<String>) {
    let toast = boxed(anchor, text, cursor);
    let rows = rows(&toast).into_iter().map(str::to_owned).collect();
    (toast, rows)
}

fn row(row: usize) -> CellRect {
    CellRect {
        row,
        column: 0,
        rows: 1,
        columns: 1,
    }
}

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
        rows(&toast),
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

/// At most 420 points, here 525 pixels, however wide the anchor, and as many rows as it needs
/// (ADR 0301, as amended).
#[test]
fn a_long_message_is_420_points_wide_and_whole() {
    let wide = CellRect {
        columns: 300,
        ..ANCHOR
    };
    let text = "word ".repeat(60);
    let (toast, rows) = said(wide, &text, None);
    // 525 less 26, in cells of 12.
    assert_eq!(Room::in_box(wide, SIZES).half, 41);
    assert!(rows.len() > 4 && !toast.cut, "{rows:?}");
    assert!(toast.boxed.unwrap().panel[2] <= 525);
    assert!(rows.iter().all(|row| row.starts_with("word")), "{rows:?}");
    let (short, _) = said(wide, "Saved a.txt", None);
    assert_eq!(short.boxed.unwrap().panel[2], 11 * 12 + 26);
}

#[test]
fn a_message_its_anchor_cannot_hold_is_cut_to_it() {
    let (toast, rows) = said(ANCHOR, &"word ".repeat(400), None);
    // 400 pixels less 28 off the edges and 26 inside, in rows of 24.
    assert_eq!((rows.len(), toast.cut), (14, true));
    let [_, y, _, height] = toast.boxed.unwrap().panel;
    assert!(y >= 20 + 14 && y + height <= 420 - 14);
}

/// A tall toast hides none of the cursor's row: it is at the end of its anchor that leaves it
/// free, or else beside it, cut (ADR 0301, as amended).
#[test]
fn a_tall_toast_leaves_the_cursors_row_free() {
    for words in [20, 40, 60, 90, 400] {
        let text = "word ".repeat(words);
        for at in 1..21 {
            let (toast, rows) = said(ANCHOR, &text, Some(row(at)));
            let covers = toast.outer.row..toast.outer.row + toast.outer.rows;
            assert!(rows.len() > 2, "{words} words, the cursor on row {at}");
            assert!(!covers.contains(&at), "{words}, row {at}: {covers:?}");
            assert!(covers.start >= 1 && covers.end <= 21, "{covers:?}");
        }
    }
    let (short, _) = said(ANCHOR, "Saved a.txt", Some(row(2)));
    assert_eq!(
        short.outer.row, 1,
        "a short one is beside the cursor's cell"
    );
}

#[test]
fn a_path_that_no_row_holds_is_its_last_name() {
    let long = "/home/someone/projects/tidepool/worktrees/spring-tides";
    for (said_as, shown) in [
        (
            format!("Worktree {long} kept: 3 files changed"),
            "Worktree …/spring-tides kept: 3 files changed",
        ),
        (
            format!("Cannot open: \"~{long}/\""),
            "Cannot open: \"…/spring-tides/\"",
        ),
        ("Wrote /home/a.rs".to_owned(), "Wrote /home/a.rs"),
        (format!("See https:/{long}"), &format!("See https:/{long}")),
    ] {
        let toast = boxed(ANCHOR, &said_as, None);
        assert_eq!((&toast.text[..], toast.cut), (shown, false));
    }
}
