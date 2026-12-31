//! Tests of the files that are not open as a program is built (ADR 0371).
//!
//! Must not depend on: the UI thread.

use super::super::tests::{STAMP, first_line, open};
use super::*;
use crate::buffer::Condition;
use crate::editor::edit_tests::edit;

const CODE: &str = "one\ntwo\nthree\n";
const W: &str = "/w";

fn w() -> &'static Path {
    Path::new(W)
}

/// An editor whose closed file `/w/a.rs` has breakpoints on `rows`, set in [`CODE`].
fn with_closed(rows: &[usize]) -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", "scratch"));
    let id = open(&mut editor, "/w/a.rs", CODE);
    for row in rows {
        editor.buffer_mut(id).unwrap().toggle_breakpoint(*row);
    }
    editor.kill_buffer(id);
    editor
}

/// Builds with the closed files having `text`, their files as `before` and `after` on the disk.
fn build(editor: &mut Editor, text: &str, before: DiskState, after: DiskState) {
    let mut files = editor.keep_built_texts(w());
    let closed = editor.closed_files_to_build(w()).into_iter();
    files.extend(closed.map(|file| {
        let path = file.path.clone();
        file.read(path, STAMP, &Rope::from(text))
    }));
    let seen: Vec<_> = files
        .into_iter()
        .map(|file| (file, before, after))
        .collect();
    editor.built_files_seen(&seen);
}

const SAME: DiskState = DiskState::File(STAMP);

fn other() -> FileStamp {
    FileStamp { len: 99, ..STAMP }
}

fn as_built(editor: &Editor) -> Vec<(usize, Result<usize, Unplaced>)> {
    let mut files = editor.breakpoints_as_built(w());
    assert_eq!(files.len(), 1, "{files:?}");
    let (location, rows) = files.pop().unwrap();
    assert_eq!(location, Path::new("/w/a.rs"));
    rows.iter().map(|of| (of.row, of.built)).collect()
}

#[test]
fn the_lines_of_a_closed_file_are_those_found_in_what_was_read() {
    let mut editor = with_closed(&[0, 1]);
    let none = Err(Unplaced::NoText);
    assert_eq!(as_built(&editor), [(0, none), (1, none)], "no build yet");
    build(&mut editor, "new\none\nx\n", SAME, SAME);
    assert_eq!(as_built(&editor), [(0, Ok(1)), (1, Err(Unplaced::Lost))]);
    assert!(editor.breakpoints_as_built(Path::new("/v")).is_empty());
    editor.forget_built_texts(w());
    assert_eq!(as_built(&editor), [(0, none), (1, none)]);
}

#[test]
fn a_file_that_changed_around_the_build_or_was_not_read_has_no_lines() {
    let mut editor = with_closed(&[0]);
    for (before, after) in [
        (DiskState::File(other()), SAME),
        (SAME, DiskState::File(other())),
        (SAME, DiskState::Gone),
    ] {
        build(&mut editor, CODE, before, after);
        assert_eq!(as_built(&editor), [(0, Err(Unplaced::OnDisk))]);
    }
    let file = editor.closed_files_to_build(w()).pop().unwrap();
    editor.built_files_seen(&[(file.not_read(Unplaced::TooLarge), SAME, SAME)]);
    assert_eq!(as_built(&editor), [(0, Err(Unplaced::TooLarge))]);
}

#[test]
fn a_file_opened_after_the_build_is_known_only_if_it_is_the_one_read() {
    let mut editor = with_closed(&[1]);
    build(&mut editor, CODE, SAME, SAME);
    let id = open(&mut editor, "/w/a.rs", CODE);
    editor.loaded(id);
    assert_eq!(as_built(&editor), [(1, Ok(1))]);
    // It goes on as any open file's.
    editor.apply_edits(id, &[edit(0..0, "new\n")]).unwrap();
    assert_eq!(as_built(&editor), [(2, Ok(1))]);
    assert_eq!(first_line(&editor, id), Err(Unplaced::Changed));

    let mut editor = with_closed(&[1]);
    build(&mut editor, CODE, SAME, SAME);
    let id = open(&mut editor, "/w/a.rs", CODE);
    let mut baseline = editor.buffer(id).unwrap().baseline().unwrap().clone();
    baseline.file = Some(other());
    editor.buffer_mut(id).unwrap().set_baseline(baseline);
    editor.loaded(id);
    assert_eq!(as_built(&editor), [(1, Err(Unplaced::Loaded))]);
}

#[test]
fn a_file_opened_while_the_build_runs_is_known_unless_it_was_edited() {
    for edits in [false, true] {
        let mut editor = with_closed(&[1]);
        let file = editor.closed_files_to_build(w()).pop().unwrap();
        let file = file.read("/w/a.rs".into(), STAMP, &Rope::from(CODE));
        let id = open(&mut editor, "/w/a.rs", CODE);
        editor.loaded(id);
        if edits {
            editor.apply_edits(id, &[edit(4..4, "x")]).unwrap();
        }
        editor.built_files_seen(&[(file, SAME, SAME)]);
        let wanted = if edits { Err(Unplaced::Unsaved) } else { Ok(1) };
        assert_eq!(as_built(&editor), [(1, wanted)]);
    }
}

#[test]
fn a_file_killed_after_the_build_keeps_its_rows_there_and_back() {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", "scratch"));
    let id = open(&mut editor, "/w/a.rs", CODE);
    editor.buffer_mut(id).unwrap().toggle_breakpoint(1);
    build(&mut editor, CODE, SAME, SAME);
    editor.apply_edits(id, &[edit(0..0, "new\n")]).unwrap();
    assert_eq!(as_built(&editor), [(2, Ok(1))]);
    editor.kill_buffer(id);
    assert_eq!(
        as_built(&editor),
        [(2, Ok(1))],
        "not taken from the program"
    );
    assert_eq!(editor.closed_files_to_build(w()).len(), 1);
    // The edit was dropped: the file is the one built from.
    let id = open(&mut editor, "/w/a.rs", CODE);
    assert_eq!(
        editor.breakpoints_as_built(w()).len(),
        0,
        "none twice while it loads"
    );
    editor.loaded(id);
    assert_eq!(as_built(&editor), [(1, Ok(1))]);
}

#[test]
fn a_condition_goes_along_from_an_open_file_and_a_closed_one() {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", "scratch"));
    let id = open(&mut editor, "/w/a.rs", CODE);
    let buffer = editor.buffer_mut(id).unwrap();
    buffer.toggle_breakpoint(1);
    buffer.toggle_breakpoint(2);
    buffer.set_breakpoint_condition(1, Condition::new("i == 5"));
    build(&mut editor, CODE, SAME, SAME);
    let conditions = |editor: &Editor| -> Vec<_> {
        let rows = editor.breakpoints_as_built(w()).pop().unwrap().1;
        let text = |of: &Condition| of.as_str().to_owned();
        (rows.iter())
            .map(|of| (of.built, of.condition.as_ref().map(text)))
            .collect()
    };
    let wanted = [(Ok(1), Some("i == 5".into())), (Ok(2), None)];
    assert_eq!(conditions(&editor), wanted);
    editor.kill_buffer(id);
    assert_eq!(conditions(&editor), wanted);
}
