//! Tests of where the cursor's row is given to the input method by its pixels (ADR 0246, PR 4):
//! below a block, under a `vscroll`, and cut by the text area's top. A block's row is as tall
//! as the block.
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

/// `l0` to `l9`, 3 bytes each, a block `height` px tall below `l1`, in a window of `rows`
/// rows. With 14: `l0` 0–10, `l1` 10–20, the block 20–34, `l2` 34–44, `l3` 44–54.
fn editor(rows: usize, height: u32) -> Editor {
    let text: String = (0..10).map(|line| format!("l{line}\n")).collect();
    let (mut editor, id) = editor_with(&text);
    editor.set_view_size(ViewSize::new(rows, 20));
    editor.set_pixel_grid(grid());
    let block = Block {
        line: 1,
        height,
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
    let mut editor = editor(6, 14);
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
    // A block of 42 px in a window of three rows: l1 and its block, 52 px, are taller than
    // the window's 30.
    let mut editor = editor(3, 42);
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
