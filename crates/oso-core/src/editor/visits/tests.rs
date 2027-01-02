//! Tests of visiting a file at a place (ADR 0114): at once in a buffer shown, or once the file
//! has loaded, with the place before on the mark ring.
//!
//! Must not depend on: threads or the file system.

use std::path::PathBuf;

use crate::buffer::Buffer;
use crate::editor::Editor;

/// An editor showing `/w/oso/a.rs`, loaded with `text`.
fn showing(text: &[u8]) -> Editor {
    let mut buffer = Buffer::visiting(PathBuf::from("/w/oso/a.rs"));
    buffer.apply_load(crate::load::decode_all(text, Default::default()));
    Editor::with_buffer(buffer)
}

#[test]
fn a_visit_at_a_place_goes_there_with_the_place_before_on_the_mark_ring() {
    let mut editor = showing("one\ntwo ünïcode needle\nthree\n".as_bytes());
    editor.windows[0].selections.move_primary(2);
    editor.request_visit_at(PathBuf::from("/w/oso/a.rs"), 1 << 20, 2, 12);
    assert!(editor.take_visits().is_empty(), "it is open already");
    let selections = &editor.windows[0].selections;
    let line = "two ünïcode needle";
    let column_12 = line.char_indices().nth(12).unwrap().0;
    assert_eq!(selections.primary().cursor, 4 + column_12);
    assert_eq!(selections.primary().mark, Some(2), "the place before");
    // A line past the end goes to the last, and a column past the line to its end.
    editor.request_visit_at(PathBuf::from("/w/oso/a.rs"), 1 << 20, 99, 99);
    assert_eq!(editor.windows[0].selections.primary().cursor, 31);
}

#[test]
fn a_visit_at_a_place_waits_for_its_file_to_show() {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", ""));
    editor.request_visit_at(PathBuf::from("/w/oso/a.rs"), 1 << 20, 2, 1);
    assert_eq!(editor.take_visits().len(), 1);
    let mut buffer = Buffer::visiting(PathBuf::from("/w/oso/a.rs"));
    buffer.apply_load(crate::load::decode_all(b"ab\ncd\n", Default::default()));
    let id = editor.add_buffer(buffer);
    editor.show(id);
    editor.loaded(id);
    assert_eq!(editor.windows[0].selections.primary().cursor, 4);
    // A visit with no place after it forgets the place.
    editor.request_visit_at(PathBuf::from("/w/oso/b.rs"), 1 << 20, 2, 1);
    editor.request_visit(PathBuf::from("/w/oso/c.rs"), 1 << 20);
    assert!(editor.visit_place.is_none());
}

#[test]
fn a_file_shown_in_another_window_goes_to_its_place_though_the_selection_came_back() {
    let mut editor = Editor::with_buffer(Buffer::from_text("list", "x"));
    editor.set_view_size(crate::window::ViewSize::new(40, 80));
    let here = editor.window().id();
    let other = (editor.split_window(crate::frame::Way::Down, true)).unwrap();
    editor.request_visit_at(PathBuf::from("/w/oso/a.rs"), 1 << 20, 2, 1);
    let id = editor.add_buffer(Buffer::visiting(PathBuf::from("/w/oso/a.rs")));
    editor.show(id);
    editor.select_window(here);
    let text = crate::load::decode_all(b"ab\ncd\n", Default::default());
    editor.buffer_mut(id).unwrap().apply_load(text);
    editor.loaded(id);
    let cursor = |window| {
        let window = editor.window_by_id(window).unwrap();
        window.selections.primary().cursor
    };
    assert_eq!((cursor(other), cursor(here)), (4, 0));
    assert_eq!(editor.window().id(), here);
}

#[test]
fn a_visit_whose_window_shows_another_buffer_lands_in_the_selected_one_or_nowhere() {
    for selected_shows_it in [true, false] {
        let mut editor = Editor::with_buffer(Buffer::from_text("other", "x"));
        editor.set_view_size(crate::window::ViewSize::new(40, 80));
        let plain = editor.window().buffer();
        let asked = editor.window().id();
        let selected = (editor.split_window(crate::frame::Way::Down, false)).unwrap();
        editor.request_visit_at(PathBuf::from("/w/oso/a.rs"), 1 << 20, 2, 1);
        let mut buffer = Buffer::visiting(PathBuf::from("/w/oso/a.rs"));
        buffer.apply_load(crate::load::decode_all(b"ab\ncd\n", Default::default()));
        let id = editor.add_buffer(buffer);
        editor.show(id);
        editor.show(plain);
        editor.select_window(selected);
        if selected_shows_it {
            editor.show(id);
        }
        editor.loaded(id);
        let cursor = |window| {
            let window = editor.window_by_id(window).unwrap();
            window.selections.primary().cursor
        };
        let landed = if selected_shows_it { 4 } else { 0 };
        assert_eq!((cursor(asked), cursor(selected)), (0, landed));
    }
}

#[test]
fn a_column_is_read_as_its_source_counts_it() {
    // `é` is two bytes, one UTF-16 unit; `😀` four bytes, two units.
    let text = crate::rope::Rope::from("x\né😀z\n");
    let line = text.line_start(1);
    assert_eq!(
        super::column_offset(&text, 1, super::VisitColumn::Chars(2)),
        line + 6
    );
    assert_eq!(
        super::column_offset(&text, 1, super::VisitColumn::Utf8(6)),
        line + 6
    );
    assert_eq!(
        super::column_offset(&text, 1, super::VisitColumn::Utf8(3)),
        line + 2,
        "back to a character's start"
    );
    assert_eq!(
        super::column_offset(&text, 1, super::VisitColumn::Utf16(3)),
        line + 6
    );
    assert_eq!(
        super::column_offset(&text, 1, super::VisitColumn::Utf16(99)),
        line + 7,
        "as far as the line goes"
    );
    assert_eq!(
        super::column_offset(&text, 9, super::VisitColumn::Chars(0)),
        text.len(),
        "the last line"
    );
}

/// `/w/oso/a.rs` of 100 lines, `line 0` to `line 99`, shown in a window of 10 rows.
fn hundred_lines() -> Editor {
    let text: String = (0..100).map(|line| format!("line {line}\n")).collect();
    let mut editor = showing(text.as_bytes());
    editor.set_view_size(crate::window::ViewSize::new(10, 40));
    editor
}

#[test]
fn a_visit_at_a_place_out_of_view_centers_it_and_one_in_view_stays() {
    let mut editor = hundred_lines();
    // Lines from 1: line 61 is row 60.
    editor.request_visit_at(PathBuf::from("/w/oso/a.rs"), 1 << 20, 61, 0);
    assert_eq!(editor.top_row(), 55);
    editor.request_visit_at(PathBuf::from("/w/oso/a.rs"), 1 << 20, 63, 0);
    assert_eq!(editor.top_row(), 55, "in view");
}

#[test]
fn a_visit_that_waits_for_its_file_lands_as_in_a_buffer_newly_shown() {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", ""));
    editor.set_view_size(crate::window::ViewSize::new(10, 40));
    editor.request_visit_at(PathBuf::from("/w/oso/a.rs"), 1 << 20, 9, 0);
    let text: String = (0..100).map(|line| format!("line {line}\n")).collect();
    let mut buffer = Buffer::visiting(PathBuf::from("/w/oso/a.rs"));
    buffer.apply_load(crate::load::decode_all(text.as_bytes(), Default::default()));
    let id = editor.add_buffer(buffer);
    editor.show(id);
    editor.loaded(id);
    // Row 8 would show from the top; it goes to the middle instead.
    assert_eq!(editor.top_row(), 3);
}

/// A buffer of `/w/oso/NAME` that has not loaded.
fn opened(editor: &mut Editor, name: &str) -> crate::buffer::BufferId {
    editor.add_buffer(Buffer::visiting(PathBuf::from("/w/oso").join(name)))
}

fn load(editor: &mut Editor, id: crate::buffer::BufferId, text: &[u8]) {
    let text = crate::load::decode_all(text, Default::default());
    editor.buffer_mut(id).unwrap().apply_load(text);
    editor.loaded(id);
}

#[test]
fn files_opened_at_places_each_go_there_as_they_first_show() {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", ""));
    let (first, second) = (opened(&mut editor, "a.rs"), opened(&mut editor, "b.rs"));
    editor.go_once_shown(first, Some((2, 1)));
    editor.go_once_shown(second, Some((3, 99)));
    editor.show(second);
    editor.show(first);
    let cursor = |editor: &Editor| editor.windows[0].selections.primary().cursor;
    // The one behind loads first, and nothing moves.
    load(&mut editor, second, b"ab\ncd\nef\ngh\n");
    assert_eq!(cursor(&editor), 0);
    load(&mut editor, first, b"ab\ncd\n");
    assert_eq!(cursor(&editor), 4);
    editor.show(second);
    assert_eq!(cursor(&editor), 8, "the third line's end");
    // Once there, it is the person's: neither comes back to its place.
    editor.windows[0].selections.move_primary(1);
    editor.show(first);
    editor.show(second);
    assert_eq!(cursor(&editor), 1);
    assert!(editor.visits.places.is_empty());
}

#[test]
fn a_place_is_forgotten_with_its_buffer_and_goes_no_farther_than_the_text() {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", ""));
    let (gone, short) = (opened(&mut editor, "a.rs"), opened(&mut editor, "b.rs"));
    editor.go_once_shown(gone, Some((2, 0)));
    editor.go_once_shown(short, Some((99, 99)));
    editor.kill_buffer(gone);
    editor.loaded(gone);
    editor.show(short);
    load(&mut editor, short, b"ab\ncd");
    assert_eq!(editor.windows[0].selections.primary().cursor, 5);
    assert!(editor.visits.places.is_empty());
}

/// Of a file named twice, at a place each or at none, the first name's place is gone to,
/// whichever of the two buffers loaded first and so stays.
#[test]
fn a_file_named_twice_goes_to_the_place_named_first() {
    let places = [
        (Some((2, 1)), Some((3, 0)), 4),
        (None, Some((3, 0)), 0),
        (Some((2, 1)), None, 4),
    ];
    for (one, two, cursor) in places {
        for first_stays in [true, false] {
            let mut editor = Editor::with_buffer(Buffer::from_text("t", ""));
            let (first, second) = (opened(&mut editor, "a.rs"), opened(&mut editor, "link.rs"));
            editor.go_once_shown(first, one);
            editor.go_once_shown(second, two);
            let (kept, dropped) = if first_stays {
                (first, second)
            } else {
                (second, first)
            };
            editor.named_as_one(dropped, kept);
            editor.kill_buffer(dropped);
            editor.show(kept);
            load(&mut editor, kept, b"ab\ncd\nef\n");
            let at = editor.windows[0].selections.primary().cursor;
            assert_eq!(at, cursor, "{one:?} {two:?} {first_stays}");
            assert!(editor.visits.places.is_empty());
        }
    }
}

/// A file the person opened stays where they are, when one named on no command line is the same.
#[test]
fn a_file_that_no_command_line_named_gets_no_place() {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", ""));
    let (open, again) = (opened(&mut editor, "a.rs"), opened(&mut editor, "b.rs"));
    editor.named_as_one(again, open);
    editor.go_once_shown(again, Some((2, 0)));
    editor.named_as_one(again, open);
    assert!(editor.visits.places.is_empty());
}
