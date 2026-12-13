//! `[ui] window_line` in the editor: the status row at each window's top or bottom
//! (ADR 0300), and none for a window that shows a page (ADR 0314).
//!
//! Must not depend on: the host; plain editors.

use crate::buffer::Buffer;
use crate::editor::Editor;
use crate::frame::{CellRect, WindowLine, WindowRegions};
use crate::window::ViewSize;

fn editor() -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.txt", "a\nb\nc"));
    editor.set_view_size(ViewSize::new(20, 60));
    editor
}

fn selected(editor: &Editor) -> WindowRegions {
    *editor.frame().regions(editor.window().id()).unwrap()
}

#[test]
fn the_status_row_moves_to_the_top_and_back_as_on_a_resize() {
    let mut editor = editor();
    let modeline = selected(&editor);
    assert_eq!(modeline.header.row, 20);
    assert!(
        !editor.set_window_line(WindowLine::Modeline),
        "nothing changed"
    );
    editor.set_window_line(WindowLine::Header);
    let header = selected(&editor);
    assert_eq!(header.header.row, 0);
    assert_eq!(header.text.row, 1);
    assert_eq!(header.text.rows, modeline.text.rows);
    assert_eq!(header.outer(), modeline.outer());
    editor.set_window_line(WindowLine::Modeline);
    assert_eq!(selected(&editor), modeline);
}

#[test]
fn a_window_that_comes_to_show_a_page_gives_up_its_header() {
    let mut editor = editor();
    editor.set_window_line(WindowLine::Header);
    let page = editor.add_page_buffer("*web: example.com*");
    let name = editor.buffer(page).unwrap().name().to_owned();
    editor.switch_to_named(&name).unwrap();
    editor.fit_gutter();
    let regions = selected(&editor);
    assert_eq!(regions.header.rows, 0);
    assert_eq!(
        regions.text,
        CellRect {
            row: 0,
            column: 0,
            rows: 21,
            columns: 60
        }
    );
    editor.switch_to_named("a.txt").unwrap();
    // As the host fits the frame after each command.
    editor.fit_gutter();
    assert_eq!(selected(&editor).header.rows, 1);
}

#[test]
fn a_page_placed_in_the_browser_area_has_no_header_and_the_rest_keep_theirs() {
    let mut editor = editor();
    editor.set_window_line(WindowLine::Header);
    let page = editor.add_page_buffer("*web: example.com*");
    let window = editor.place_page(page).unwrap().window();
    let regions = *editor.frame().regions(window).unwrap();
    assert_eq!(regions.header.rows, 0);
    assert_eq!(regions.text.row, regions.outer().row);
    assert_eq!(selected(&editor).header.rows, 1);
}
