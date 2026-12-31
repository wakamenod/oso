//! Tests of a listing's icons (ADR 0355): which rows have them, where, and how rarely they change.
//!
//! Must not depend on: the window or the renderer; the cells are read.

use std::path::PathBuf;

use oso_core::editor::{ListingShown, NameField};
use oso_core::frame::FrameSize;
use oso_core::selection::SelectionSet;
use oso_core::syntax::Highlights;

use super::super::sprites;
use super::*;
use crate::sessions::list::SpaceBands;
use crate::terminal::hosted::Terminals;

/// A listing of `count` files after `.` and `..`, in a window of 20 rows, and what the host gives of
/// it.
fn listing(count: usize) -> (Editor, Listed) {
    let names: Vec<String> = ([".".to_owned(), "..".to_owned()].into_iter())
        .chain((0..count).map(|at| format!("f{at:04}.rs")))
        .collect();
    let mut text = String::from("  /tmp/d:\n");
    for name in &names {
        text.push_str(&format!("  -rw-     {name}\n"));
    }
    let mut editor = Editor::default();
    let columns = 60;
    editor.set_frame_size(FrameSize { rows: 20, columns });
    let id = editor.add_listing(PathBuf::from("/tmp/d"));
    editor.show(id);
    let record = oso_core::editor::Listing {
        directory: PathBuf::from("/tmp/d"),
        header_lines: 1,
        name_column: 11,
        rows: names.len(),
        details: true,
        ..Default::default()
    };
    let shown = ListingShown {
        record,
        highlights: Highlights::new(text.len()),
        resolved: Some(vec![PathBuf::from("/tmp/d")]),
        line: 1,
        lines: Vec::new(),
    };
    let loaded = oso_core::load::decode_all(text.as_bytes(), Default::default());
    assert!(editor.set_listing_text(id, loaded, shown).is_none());
    let rows = names.iter().map(|name| Row {
        name: name.into(),
        enters: name.starts_with('.'),
        modified: None,
        len: 0,
        face: None,
        name_len: name.len(),
        target_len: None,
    });
    let listed = Listed {
        buffer: id,
        rows: rows.collect(),
        header_lines: 1,
        icon_column: 8,
    };
    (editor, listed)
}

/// Lays the windows out and fills in their icons, as a frame does.
fn frame(editor: &Editor, listed: &[Listed], cells: &mut Vec<WindowCells>) {
    let (bands, terminals) = (SpaceBands::default(), Terminals::default());
    super::super::fill(editor, (&bands, &terminals), cells);
    fill(editor, listed, cells);
}

/// Moves point to `line` and scrolls the window to it.
fn go_to(editor: &mut Editor, line: usize) {
    let at = editor.buffer(editor.window().buffer()).unwrap();
    let at = at.text().line_start(line);
    editor.current_mut().0.selections = SelectionSet::new(at);
    editor.follow_cursor();
}

#[test]
fn every_row_has_its_icon_over_the_blanks_before_its_name_and_the_header_has_none() {
    let (editor, listed) = listing(5);
    let mut cells = Vec::new();
    frame(&editor, std::slice::from_ref(&listed), &mut cells);
    let text = editor.buffer(listed.buffer).unwrap().text().to_string();
    let icons = sprites(false, &cells[0]).icons;
    assert_eq!(icons.len(), 7);
    let mut at = text.find('\n').unwrap() + 1;
    for ((icon_at, icon, _), row) in icons.iter().zip(text.lines().skip(1)) {
        assert_eq!(*icon_at, at + 8);
        assert_eq!(&text[*icon_at..*icon_at + 3], "   ");
        let folder = row.ends_with('.');
        assert_eq!(*icon, if folder { Icon::Folder } else { Icon::Rust });
        at += row.len() + 1;
    }
    // With `[ui] marks = "text"` nothing is drawn, also while the old rows still show.
    assert!(sprites(true, &cells[0]).icons.is_empty());
}

#[test]
fn icons_change_only_as_the_view_enters_another_block() {
    let (mut editor, listed) = listing(2_000);
    let listed = std::slice::from_ref(&listed);
    let mut cells = Vec::new();
    let mut changes = 0;
    let mut before = Vec::new();
    for line in 1..1_000 {
        go_to(&mut editor, line);
        frame(&editor, listed, &mut cells);
        let icons = sprites(false, &cells[0]).icons;
        changes += usize::from(icons != &before[..]);
        before = icons.to_vec();
        // Every row in view has its own.
        let text = editor.buffer(listed[0].buffer).unwrap().text();
        let regions = editor.regions(editor.window().id()).unwrap();
        for row in cells[0].screen.in_view(regions.text.rows) {
            let line = text.offset_to_point(row.start).row;
            let at = text.line_start(line) + 8;
            assert_eq!(line > 0, icons.iter().any(|icon| icon.0 == at), "{line}");
        }
        assert!(icons.len() <= 2 * BLOCK);
    }
    // Into four blocks, and out of the first three.
    assert_eq!(changes, 7);
}

#[test]
fn the_icons_follow_their_rows_as_names_are_edited() {
    let (mut editor, listed) = listing(3);
    let id = listed.buffer;
    let listed = [listed];
    let mut cells = Vec::new();
    frame(&editor, &listed, &mut cells);
    let field = NameField {
        line: 3,
        len: "f0000.rs".len(),
        target: None,
    };
    assert!(editor.edit_listing_names(id, &[field]));
    let text = editor.buffer(id).unwrap().text().to_string();
    let name = text.find("f0000").unwrap();
    let longer = oso_core::buffer::Replacement {
        range: name..name + 5,
        text: "a much longer name",
    };
    editor.apply_edits(id, &[longer]).unwrap();
    frame(&editor, &listed, &mut cells);
    let text = editor.buffer(id).unwrap().text().to_string();
    let icons = sprites(false, &cells[0]).icons;
    let at = |name: &str| text.find(name).unwrap() - 3;
    assert_eq!(icons[2].0, at("a much"));
    assert_eq!(icons[3].0, at("f0001"));
    // The row table's name until it is listed again.
    assert_eq!(icons[2].1, Icon::Rust);
}

#[test]
fn a_window_that_leaves_the_listing_loses_its_icons() {
    let (mut editor, listed) = listing(5);
    let mut cells = Vec::new();
    frame(&editor, std::slice::from_ref(&listed), &mut cells);
    assert!(!sprites(false, &cells[0]).icons.is_empty());
    let other = editor.add_buffer(oso_core::buffer::Buffer::from_text("other", "text"));
    editor.show(other);
    frame(&editor, &[listed], &mut cells);
    assert!(sprites(false, &cells[0]).icons.is_empty());
}

#[test]
fn blocks_are_whole() {
    assert_eq!(blocks(0..1), 0..256);
    assert_eq!(blocks(0..256), 0..256);
    assert_eq!(blocks(255..257), 0..512);
    assert_eq!(blocks(256..300), 256..512);
}
