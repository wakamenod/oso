//! Tests of where the cursor's row is given to the input method by its pixels (ADR 0246, PR 4):
//! below a block's rows, under a `vscroll`, and cut by the text area's top. Blocks' rows are
//! weighed apart from rows of text, as only tests do until blocks have heights of their own.
//!
//! Must not depend on: `command` or `keymap`; these run on the editor alone.

use crate::display_map::{Block, Preedit};
use crate::editor::Editor;
use crate::editor::edit_tests::editor_with;
use crate::frame::{PixelGrid, PixelRect};
use crate::selection::SelectionSet;
use crate::window::{TopPx, ViewSize};

/// Cells 8 by 10 px.
fn grid() -> PixelGrid {
    PixelGrid::new(8.0, 10.0)
}

/// `l0` to `l9`, 3 bytes each, two rows of a block below `l1`, 7 px each, in a window of
/// `rows` rows: `l0` 0–10, `l1` 10–20, the block 20–34, `l2` 34–44, `l3` 44–54.
fn editor(rows: usize, block_rows: u32) -> Editor {
    let text: String = (0..10).map(|line| format!("l{line}\n")).collect();
    let (mut editor, id) = editor_with(&text);
    editor.set_view_size(ViewSize::new(rows, 20));
    editor.set_pixel_grid(grid());
    editor.weigh_block_rows(7);
    let block = Block {
        line: 1,
        rows: block_rows,
        key: 1,
    };
    editor.set_blocks(id, 0..11, &[block]);
    editor
}

fn at(editor: &mut Editor, offset: usize) {
    editor.current_mut().0.selections = SelectionSet::new(offset);
}

#[test]
fn the_cursors_area_below_a_block_is_at_its_rows_pixels() {
    let mut editor = editor(6, 2);
    at(&mut editor, 6);
    let text = grid().rect(editor.tiled_regions().text);
    let area = PixelRect {
        x: text.x,
        y: text.y + 34.0,
        width: 8.0,
        height: 10.0,
    };
    assert_eq!(editor.cursor_area(grid()), Some(area));
    // A composition starts there too.
    editor.set_preedit(Some(Preedit::new("か".into(), None)));
    let mut positions = Vec::new();
    let first = editor.preedit_layout(grid(), &mut positions).unwrap();
    assert_eq!((first.y, first.height), (area.y, area.height));
}

#[test]
fn a_row_the_window_s_top_cuts_gives_what_shows_of_it() {
    // Six rows of the block, 42 px, in a window of three rows: l1 and its block, 52 px, are
    // taller than the window's 30.
    let mut editor = editor(3, 6);
    at(&mut editor, 3);
    let display = editor.current().1.display();
    let moved = editor
        .current_mut()
        .0
        .set_view_px(TopPx { row: 1, vscroll: 4 }, &display);
    assert!(moved);
    let text = grid().rect(editor.tiled_regions().text);
    let area = editor.cursor_area(grid()).unwrap();
    assert_eq!(
        (area.y, area.height),
        (text.y, 6.0),
        "the 6 px of l1 in view"
    );
    // Scrolled past l1: no place.
    let moved = editor.current_mut().0.set_view_px(
        TopPx {
            row: 1,
            vscroll: 12,
        },
        &display,
    );
    assert!(moved);
    assert_eq!(editor.cursor_area(grid()), None);
}
