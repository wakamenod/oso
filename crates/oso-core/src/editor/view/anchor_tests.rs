//! Where floats are anchored (ADR 0315, step 2): the editing area, the tiled area less the
//! browser area at its right, so no float reaches a page there.
//!
//! Must not depend on: the host; plain editors.

use crate::buffer::Buffer;
use crate::editor::Editor;
use crate::frame::{CellRect, FloatFamily, FrameSize, WindowLine, float_regions};
use crate::window::WindowId;

fn editor(columns: usize) -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.txt", "a\nb\nc"));
    editor.set_frame_size(FrameSize { rows: 40, columns });
    editor
}

fn placed(editor: &mut Editor) -> WindowId {
    let page = editor.add_buffer(Buffer::page("*web: example.com*"));
    editor.place_page(page).expect("a page").window()
}

fn outer(editor: &Editor, window: WindowId) -> CellRect {
    editor.frame().regions(window).unwrap().outer()
}

#[test]
fn without_the_browser_area_every_family_has_the_tiled_area() {
    let editor = editor(200);
    for family in [FloatFamily::Ask, FloatFamily::View] {
        assert_eq!(editor.float_anchor(family), editor.frame().tiled());
    }
}

#[test]
fn the_anchor_ends_where_the_browser_area_begins() {
    let mut editor = editor(200);
    let tree = editor.window().id();
    let page = placed(&mut editor);
    let area = outer(&editor, page);
    let tiled = editor.frame().tiled();
    for family in [FloatFamily::Ask, FloatFamily::View] {
        let anchor = editor.float_anchor(family);
        assert_eq!(
            anchor,
            CellRect {
                columns: area.column,
                ..tiled
            }
        );
        // The tree's window, its divider with the area included, fills it.
        let tree = outer(&editor, tree);
        assert_eq!(anchor.column + anchor.columns, tree.column + tree.columns);
    }
    // A prompt's float, centred in it, leaves the page alone.
    let float = float_regions(editor.float_anchor(FloatFamily::Ask), 1).outer;
    assert!(float.column + float.columns <= area.column);
}

#[test]
fn split_area_windows_end_it_at_their_left_edge() {
    let mut editor = editor(200);
    let first = placed(&mut editor);
    let second = placed(&mut editor);
    let column = outer(&editor, first).column;
    assert_eq!(outer(&editor, second).column, column, "stacked");
    assert_eq!(editor.float_anchor(FloatFamily::View).columns, column);
}

#[test]
fn the_anchor_starts_below_the_headers_with_the_area_shown() {
    let mut editor = editor(200);
    editor.set_window_line(WindowLine::Header);
    let page = placed(&mut editor);
    let anchor = editor.float_anchor(FloatFamily::Ask);
    assert_eq!(anchor.row, 1, "below the tree's header");
    assert_eq!(anchor.row + anchor.rows, editor.frame().tiled().rows + 1);
    assert_eq!(anchor.columns, outer(&editor, page).column);
}

#[test]
fn a_hidden_area_or_one_with_no_cells_gives_the_tiled_area_back() {
    let mut editor = editor(200);
    placed(&mut editor);
    assert_ne!(
        editor.float_anchor(FloatFamily::View),
        editor.frame().tiled()
    );
    editor.set_area_shown(false);
    assert_eq!(
        editor.float_anchor(FloatFamily::View),
        editor.frame().tiled()
    );
    editor.set_area_shown(true);
    editor.set_frame_size(FrameSize {
        rows: 40,
        columns: 30,
    });
    assert!(editor.area_shown() && !editor.area_has_cells());
    assert_eq!(
        editor.float_anchor(FloatFamily::Ask),
        editor.frame().tiled()
    );
}
