//! Tests of a buffer's conflicts through [`Editor`] (ADR 0335): found as the text loads, moved
//! by edits, and found again after an undo or an edit that touches a marker. Markers are built
//! at run time, so this file holds none at a line's start for the repository's marker check.
//!
//! Must not depend on: `command` or `keymap`; the scans the host runs are run here.

use crate::buffer::{Buffer, Replacement};
use crate::conflict::{self, MARK};
use crate::editor::Editor;

fn mark(c: char) -> String {
    c.to_string().repeat(MARK)
}

/// `a`, a conflict of one line a side, and `b`.
fn conflicted() -> String {
    format!(
        "a\n{} HEAD\nours\n{}\ntheirs\n{} topic\nb\n",
        mark('<'),
        mark('='),
        mark('>')
    )
}

fn editor_with(buffer: Buffer) -> (Editor, crate::buffer::BufferId) {
    let editor = Editor::with_buffer(buffer);
    let id = editor.window().buffer();
    (editor, id)
}

#[test]
fn a_loaded_text_with_a_whole_conflict_turns_the_mode_on() {
    let buffer = Buffer::from_bytes("a.rs", conflicted().as_bytes());
    assert!(buffer.smerge());
    assert_eq!(buffer.conflicts().len(), 1);
    let plain = Buffer::from_bytes("b.rs", format!("{}\nx\n", mark('=')).as_bytes());
    assert!(!plain.smerge());
}

#[test]
fn edits_move_the_list_and_one_that_breaks_a_marker_asks_for_a_scan() {
    let (mut editor, id) = editor_with(Buffer::from_bytes("a.rs", conflicted().as_bytes()));
    editor
        .apply_edits(
            id,
            &[Replacement {
                range: 0..0,
                text: "zz\n",
            }],
        )
        .unwrap();
    let buffer = editor.buffer_mut(id).unwrap();
    let found = buffer.conflicts()[0];
    assert!(
        conflict::holds(buffer.text(), &found),
        "moved with the text"
    );
    assert!(buffer.take_conflict_scan().is_none(), "no marker touched");
    // Typing in the middle marker breaks it.
    let middle = found.middle + 3;
    editor
        .apply_edits(
            id,
            &[Replacement {
                range: middle..middle,
                text: "x",
            }],
        )
        .unwrap();
    let buffer = editor.buffer_mut(id).unwrap();
    assert!(!conflict::holds(buffer.text(), &buffer.conflicts()[0]));
    assert!(buffer.take_conflict_scan().is_some());
    assert_eq!(buffer.prune_conflicts(), 0);
    assert!(!buffer.smerge(), "none left turns it off");
}

#[test]
fn an_undo_that_brings_a_conflict_back_asks_for_a_scan_that_turns_the_mode_on() {
    let text = conflicted();
    let (mut editor, id) = editor_with(Buffer::from_bytes("a.rs", text.as_bytes()));
    let whole = {
        let buffer = editor.buffer(id).unwrap();
        conflict::sides(buffer.text(), &buffer.conflicts()[0]).whole
    };
    editor
        .apply_edits(
            id,
            &[Replacement {
                range: whole,
                text: "ours\n",
            }],
        )
        .unwrap();
    let buffer = editor.buffer_mut(id).unwrap();
    let _ = buffer.take_conflict_scan();
    assert_eq!(buffer.prune_conflicts(), 0);
    editor.undo().unwrap();
    let buffer = editor.buffer_mut(id).unwrap();
    let (rope, revision) = buffer
        .take_conflict_scan()
        .expect("an undo asks for a scan");
    assert!(buffer.conflicts_scanned(revision, conflict::scan(&rope)));
    assert!(buffer.smerge());
}

#[test]
fn a_scan_of_an_older_text_is_dropped_and_asked_again() {
    let (mut editor, id) = editor_with(Buffer::from_bytes("a.rs", conflicted().as_bytes()));
    editor.buffer_mut(id).unwrap().set_smerge(true);
    let (rope, revision) = editor.buffer_mut(id).unwrap().take_conflict_scan().unwrap();
    editor
        .apply_edits(
            id,
            &[Replacement {
                range: 0..0,
                text: "x",
            }],
        )
        .unwrap();
    let buffer = editor.buffer_mut(id).unwrap();
    assert!(!buffer.conflicts_scanned(revision, conflict::scan(&rope)));
    assert!(buffer.take_conflict_scan().is_some());
}

#[test]
fn a_typed_marker_asks_for_a_scan_once_the_mode_was_on() {
    let lines = format!("{}\nx\n{}\ny\n{}\n", mark('<'), mark('='), mark('>'));
    let (mut editor, id) = editor_with(Buffer::from_bytes("a.rs", lines.as_bytes()));
    let end = lines.len();
    editor
        .apply_edits(
            id,
            &[Replacement {
                range: end..end,
                text: &mark('<'),
            }],
        )
        .unwrap();
    assert!(
        editor
            .buffer_mut(id)
            .unwrap()
            .take_conflict_scan()
            .is_some()
    );
    // Never on: nothing asks.
    let (mut plain, id) = editor_with(Buffer::from_bytes("b.rs", b"x\n"));
    plain
        .apply_edits(
            id,
            &[Replacement {
                range: 2..2,
                text: &mark('<'),
            }],
        )
        .unwrap();
    assert!(plain.buffer_mut(id).unwrap().take_conflict_scan().is_none());
}

#[test]
fn a_buffer_that_may_hold_secrets_shows_no_mode() {
    let mut buffer = Buffer::visiting(std::path::PathBuf::from("/tmp/.env"));
    buffer.judge_secret(Some(&[std::path::PathBuf::from("/tmp/.env")]));
    buffer.apply_load(crate::load::decode_all(
        conflicted().as_bytes(),
        crate::display_map::TabWidth::default(),
    ));
    assert!(!buffer.smerge());
    assert!(buffer.take_conflict_scan().is_none());
}

/// The rows of each band in view, as screen rows from the text's first.
fn bands(editor: &Editor) -> [Vec<usize>; 5] {
    let window = editor.window().id();
    let mut screen = crate::window::Screen::default();
    editor.screen_of(window, &mut screen);
    let mut cells = crate::editor::ReviewCells::default();
    editor.review_cells(window, &screen, &mut cells);
    let top = editor.tiled_regions().text.row;
    let rows = |list: &[crate::frame::CellRect]| list.iter().map(|rect| rect.row - top).collect();
    [
        rows(&cells.removed),
        rows(&cells.changed),
        rows(&cells.added),
        rows(&cells.headers),
        rows(&cells.markers),
    ]
}

#[test]
fn the_sides_take_the_diff_bands_and_the_markers_the_headers_band() {
    let lines = format!(
        "a\n{} HEAD\nours\n{} base\nbase\n{}\ntheirs\n{} topic\nb\n",
        mark('<'),
        mark('|'),
        mark('='),
        mark('>')
    );
    let (mut editor, id) = editor_with(Buffer::from_bytes("a.rs", lines.as_bytes()));
    editor.set_view_size(crate::window::ViewSize::new(20, 40));
    let [removed, changed, added, headers, markers] = bands(&editor);
    assert_eq!((removed, changed, added), (vec![2], vec![4], vec![6]));
    assert_eq!(headers, [1, 3, 5, 7]);
    assert_eq!(markers, headers);
    let mut status = crate::editor::Status::default();
    editor.status_into(editor.window().id(), &mut status);
    assert!(
        status.modeline().contains(" SMerge"),
        "{}",
        status.modeline()
    );
    // Off by hand: no band and no word.
    editor.buffer_mut(id).unwrap().set_smerge(false);
    assert!(bands(&editor).iter().all(Vec::is_empty));
    editor.status_into(editor.window().id(), &mut status);
    assert!(!status.modeline().contains("SMerge"));
}
