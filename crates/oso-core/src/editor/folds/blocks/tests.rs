//! Tests that blocks reach every window on their buffer at once (ADR 0250), wrapped or not, and
//! that motion and scrolling go past their rows: no cursor and no window's top is on one. Rows
//! of text are a pixel tall here, as the frame has no grid; a block's row is as tall as the
//! block (ADR 0246).
//!
//! Must not depend on: `command` or `keymap`.

use crate::display_map::Block;
use crate::editor::Editor;
use crate::editor::VisualAids;
use crate::editor::edit_tests::editor_with;
use crate::editor::wrap_tests::settle;
use crate::frame::PixelGrid;
use crate::motion;
use crate::selection::SelectionSet;
use crate::window::{Recenter, ViewSize, WindowId};

/// Ten lines, `l0` to `l9`, each 3 bytes with its line break.
fn lines() -> String {
    (0..10).map(|line| format!("l{line}\n")).collect()
}

fn block(line: usize, height: u32) -> Block {
    Block {
        line,
        height,
        key: line as u64,
    }
}

/// The selected window's top row, its primary cursor's row and its rows, as scrolling counts
/// them.
fn rows(editor: &Editor) -> (usize, usize, usize) {
    let (window, buffer) = editor.current();
    let display = buffer.display();
    (
        window.top_row(&display),
        window.cursor_row(&display),
        window.row_count(&display),
    )
}

/// Moves the primary cursor `n` lines, as `C-n` does, and the view after it.
fn next_line(editor: &mut Editor, n: isize) {
    let display = editor.current().1.display();
    let window = editor.current_mut().0;
    let _ = window.selections.update(|selection| {
        let _ = motion::move_lines(&display, selection, n, [1, 1]);
        Ok::<(), ()>(())
    });
    editor.follow_cursor();
}

fn at(editor: &mut Editor, offset: usize) {
    editor.current_mut().0.selections = SelectionSet::new(offset);
}

#[test]
fn blocks_reach_a_window_that_does_not_wrap_and_change_no_revision() {
    let (mut editor, id) = editor_with(&lines());
    editor.set_view_size(ViewSize::new(8, 20));
    let revision = editor.buffer(id).unwrap().revision();
    assert_eq!(rows(&editor).2, 11);
    assert!(editor.set_blocks(id, 0..11, &[block(1, 3), block(4, 2)]));
    assert_eq!(rows(&editor).2, 13, "a row each");
    assert!(editor.window().wrap().is_some_and(|wrap| !wrap.wraps()));
    assert_eq!(editor.buffer(id).unwrap().revision(), revision);
    assert!(
        !editor.set_blocks(id, 0..11, &[block(1, 3), block(4, 2)]),
        "the same"
    );
    // All gone: the window counts a row a line again, with no rows of its own.
    assert!(editor.set_blocks(id, 0..11, &[]));
    assert_eq!(rows(&editor).2, 11);
    assert!(editor.window().wrap().is_none());
}

#[test]
fn a_wrapped_window_counts_a_blocks_row_after_its_lines_last() {
    let text = format!("{}\nshort\n", "word ".repeat(10));
    let (mut editor, id) = editor_with(&text);
    editor.set_view_size(ViewSize::new(8, 20));
    assert!(editor.set_wraps(id, true));
    settle(&mut editor);
    let before = rows(&editor).2;
    assert!(editor.set_blocks(id, 0..3, &[block(0, 4)]));
    settle(&mut editor);
    assert_eq!(rows(&editor).2, before + 1);
    // The cursor on `short` is past the long line's rows and the block's.
    at(&mut editor, text.find("short").unwrap());
    let (window, buffer) = editor.current();
    let display = buffer.display();
    let wrapped_rows = window.wrap().unwrap().row_count() - 2;
    assert_eq!(window.cursor_row(&display), wrapped_rows + 1);
}

#[test]
fn c_n_goes_over_a_block_and_back() {
    let (mut editor, id) = editor_with(&lines());
    editor.set_view_size(ViewSize::new(8, 20));
    editor.set_blocks(id, 0..11, &[block(1, 3)]);
    at(&mut editor, 3);
    assert_eq!(rows(&editor).1, 1);
    next_line(&mut editor, 1);
    assert_eq!(editor.window().selections.primary().cursor, 6, "on l2");
    assert_eq!(rows(&editor).1, 3, "past the block's row");
    next_line(&mut editor, -1);
    assert_eq!(rows(&editor).1, 1);
}

#[test]
fn the_top_never_rests_in_a_block() {
    let (mut editor, id) = editor_with(&lines());
    editor.set_view_size(ViewSize::new(4, 20));
    editor.set_blocks(id, 0..11, &[block(1, 3)]);
    at(&mut editor, 0);
    // C-v by one row from l0, then l1: the next is the block's, so the top goes past it.
    editor.scroll_lines(1).unwrap();
    assert_eq!(rows(&editor).0, 1, "l1");
    editor.scroll_lines(1).unwrap();
    assert_eq!(rows(&editor).0, 3, "l2, after the block");
    // Back up by one: the block's row goes to its line.
    editor.scroll_lines(-1).unwrap();
    assert_eq!(rows(&editor).0, 1);
    // The wheel, any way, leaves the top on a line.
    for delta in [1, 2, 1, -3, 2, 2, -1, 3, -2] {
        let id = editor.window().id();
        editor.scroll_view(id, delta);
        let (window, buffer) = editor.current();
        let display = buffer.display();
        let top = window.top_row(&display);
        let rows = window.rows(&display);
        assert_eq!(rows.text_row(top, false), top, "after {delta}");
        let cursor = window.cursor_row(&display);
        assert!(
            top <= cursor && cursor < top + 4,
            "the cursor stays in view"
        );
    }
}

#[test]
fn a_block_taller_than_the_window_is_scrolled_into_by_its_vscroll() {
    let (mut editor, id) = editor_with(&lines());
    editor.set_view_size(ViewSize::new(4, 20));
    editor.set_blocks(id, 0..11, &[block(1, 10)]);
    at(&mut editor, 3);
    editor.follow_cursor();
    assert_eq!(rows(&editor).0, 0);
    // C-n onto l2, 11 px down: the view follows by the fewest pixels, into l1's block, with
    // l2 its last row (ADR 0246).
    next_line(&mut editor, 1);
    let (top, cursor, _) = rows(&editor);
    assert_eq!((top, cursor, editor.window().vscroll()), (1, 3, 8));
    // C-p onto l1, whose block shows: it counts as in view, as point on an Emacs image line
    // scrolled into.
    next_line(&mut editor, -1);
    let (top, cursor, _) = rows(&editor);
    assert_eq!((top, cursor, editor.window().vscroll()), (1, 1, 8));
    next_line(&mut editor, -1);
    let (top, cursor, _) = rows(&editor);
    assert_eq!((top, cursor, editor.window().vscroll()), (0, 0, 0));
}

#[test]
fn recenter_and_follow_keep_the_cursor_in_view_near_a_block() {
    let (mut editor, id) = editor_with(&lines());
    editor.set_view_size(ViewSize::new(5, 20));
    editor.set_blocks(id, 0..11, &[block(2, 3), block(5, 2)]);
    for line in 0..10 {
        at(&mut editor, line * 3);
        for target in [Recenter::Middle, Recenter::Line(0), Recenter::Line(-1)] {
            editor.recenter(target);
            editor.follow_cursor();
            let (top, cursor, _) = rows(&editor);
            assert!(top <= cursor && cursor < top + 5, "line {line} {target:?}");
            let (window, buffer) = editor.current();
            let display = buffer.display();
            assert_eq!(window.rows(&display).text_row(top, false), top);
        }
    }
}

#[test]
fn the_gutter_and_the_current_lines_band_leave_a_blocks_row_out() {
    let (mut editor, id) = editor_with(&lines());
    editor.set_view_size(ViewSize::new(8, 20));
    editor.set_visual_aids(VisualAids {
        line_numbers: true,
        current_line: true,
        whitespace: true,
        ..VisualAids::default()
    });
    editor.set_blocks(id, 0..11, &[block(1, 2)]);
    at(&mut editor, 3);
    let screen = editor.screen_now();
    let window = editor.tiled().0.id();
    let mut gutter = crate::editor::gutter::Gutter::default();
    editor.gutter_into(window, &screen, &mut gutter);
    let rows: Vec<(String, bool)> = gutter
        .rows()
        .map(|(text, current)| (text.trim().to_owned(), current))
        .collect();
    assert_eq!(
        rows[..5],
        [
            ("1".to_owned(), false),
            ("2".to_owned(), true),
            (String::new(), false),
            ("3".to_owned(), false),
            ("4".to_owned(), false),
        ]
    );
    let band = editor.current_line_cells(window, &screen).unwrap();
    assert_eq!((band.row, band.rows), (1, 1), "l1's row alone");
    // No trailing-whitespace cells on the block's row.
    let mut cells = Vec::new();
    editor.trailing_cells(window, &screen, &mut cells);
    assert!(cells.iter().all(|cell| cell.row != 2));
}

#[test]
fn a_screens_rows_hold_a_blocks_after_its_line() {
    let (mut editor, id) = editor_with(&lines());
    editor.set_view_size(ViewSize::new(6, 20));
    editor.set_blocks(id, 0..11, &[block(0, 2)]);
    let screen = editor.screen_now();
    let blocks: Vec<Option<(u64, u32)>> = screen
        .rows()
        .iter()
        .map(|row| row.block.map(|block| (block.key, row.height)))
        .collect();
    // l0, its block 2 px tall, then l1 to l3: the window's 6 px in five rows.
    assert_eq!(blocks, [None, Some((0, 2)), None, None, None]);
}

#[test]
fn a_window_reaches_the_rows_any_pixel_of_which_it_shows() {
    let (mut editor, id) = editor_with(&lines());
    editor.set_view_size(ViewSize::new(4, 20));
    editor.set_pixel_grid(PixelGrid::new(8.0, 10.0));
    let window = editor.window().id();
    // No blocks: its 4 rows.
    assert!(editor.reaches(window, 3));
    assert!(!editor.reaches(window, 4));
    // `l0` 0–10, `l1` 10–20, its block 20–45: the block shows in part, `l2` not.
    editor.set_blocks(id, 0..11, &[block(1, 25)]);
    assert!(editor.reaches(window, 2));
    assert!(!editor.reaches(window, 3));
    // Blocks of 2 px below `l0` to `l2`: `l3`, the seventh row, 36–46, shows in part.
    editor.set_blocks(id, 0..11, &[block(0, 2), block(1, 2), block(2, 2)]);
    assert!(editor.reaches(window, 6));
    assert!(!editor.reaches(window, 7));
    assert!(!editor.reaches(WindowId::new(99), 0), "no such window");
}
