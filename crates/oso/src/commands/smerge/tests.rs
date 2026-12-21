//! Tests of smerge-mode's commands: moves, keeps with one cursor and several, one undo for a
//! keep, what the echo area says, and the mode on and off. Markers are built at run time, so this
//! file holds none at a line's start for the repository's marker check to trip on.
//!
//! Must not depend on: `app` or threads: a scan a command asks for is run here.

use oso_core::buffer::Buffer;
use oso_core::command::Args;
use oso_core::conflict::{self, MARK};
use oso_core::editor::Editor;
use oso_core::selection::{Selection, SelectionSet};
use oso_core::window::ViewSize;

use super::NONE_LEFT;
use crate::commands::tests::{cursor, run};

fn mark(c: char) -> String {
    c.to_string().repeat(MARK)
}

/// Two conflicts: a two-way one, then one with a base.
fn two() -> String {
    let (l, b, m, g) = (mark('<'), mark('|'), mark('='), mark('>'));
    format!(
        "a\n{l} HEAD\nours 1\n{m}\ntheirs 1\n{g} topic\nb\n\
         {l} HEAD\nours 2\n{b} base\nbase 2\n{m}\ntheirs 2\n{g} topic\nc\n"
    )
}

fn editor_with(text: &str) -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_bytes("a.rs", text.as_bytes()));
    editor.set_view_size(ViewSize::new(10, 40));
    editor
}

fn text(editor: &Editor) -> String {
    editor.current().1.text().to_string()
}

fn line_start(editor: &Editor, row: usize) -> usize {
    editor.current().1.text().line_start(row)
}

/// What the echo area says.
fn echo(editor: &Editor) -> String {
    let mut status = oso_core::editor::Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    status.echo
}

/// Runs the scan a command asked for, as the host would.
fn scan(editor: &mut Editor) {
    let id = editor.window().buffer();
    let buffer = editor.buffer_mut(id).unwrap();
    if let Some((rope, revision)) = buffer.take_conflict_scan() {
        assert!(buffer.conflicts_scanned(revision, conflict::scan(&rope)));
    }
}

#[test]
fn next_and_prev_go_by_upper_markers_and_say_when_none_is_left() {
    let mut editor = editor_with(&two());
    assert!(editor.current().1.smerge());
    assert_eq!(run(&mut editor, "smerge-next", Args::NONE).0, Ok(()));
    assert_eq!(cursor(&editor), line_start(&editor, 1));
    assert_eq!(run(&mut editor, "smerge-next", Args::NONE).0, Ok(()));
    assert_eq!(cursor(&editor), line_start(&editor, 7));
    assert_eq!(
        run(&mut editor, "smerge-next", Args::NONE).0,
        Err("No next conflict".to_owned())
    );
    // From inside the second, back goes to its start, then to the first's.
    editor.current_mut().0.selections = SelectionSet::new(line_start(&editor, 9));
    assert_eq!(run(&mut editor, "smerge-prev", Args::NONE).0, Ok(()));
    assert_eq!(cursor(&editor), line_start(&editor, 7));
    assert_eq!(
        run(&mut editor, "smerge-prev", Args::numeric(5)).0,
        Err("No previous conflict".to_owned())
    );
    assert_eq!(
        cursor(&editor),
        line_start(&editor, 1),
        "as far as there is"
    );
}

#[test]
fn a_keep_replaces_the_conflict_and_one_undo_brings_it_back() {
    let before = two();
    let mut editor = editor_with(&before);
    editor.current_mut().0.selections = SelectionSet::new(line_start(&editor, 2));
    assert_eq!(run(&mut editor, "smerge-keep-lower", Args::NONE).0, Ok(()));
    assert!(text(&editor).starts_with("a\ntheirs 1\nb\n"));
    assert_eq!(cursor(&editor), 2, "at the start of what was kept");
    assert_eq!(echo(&editor), "Kept the lower side; 1 conflict left");
    assert!(editor.current().1.smerge());
    editor.undo().unwrap();
    assert_eq!(text(&editor), before);
}

#[test]
fn each_keep_writes_its_side_and_the_last_says_how_to_stage() {
    let cases = [
        ("smerge-keep-upper", "ours 2\n"),
        ("smerge-keep-base", "base 2\n"),
        ("smerge-keep-lower", "theirs 2\n"),
        ("smerge-keep-all", "ours 2\nbase 2\ntheirs 2\n"),
    ];
    for (command, kept) in cases {
        let mut editor = editor_with(&two());
        editor.current_mut().0.selections = SelectionSet::new(line_start(&editor, 2));
        assert_eq!(run(&mut editor, "smerge-keep-upper", Args::NONE).0, Ok(()));
        let at = line_start(&editor, 4);
        editor.current_mut().0.selections = SelectionSet::new(at);
        assert_eq!(run(&mut editor, command, Args::NONE).0, Ok(()), "{command}");
        assert!(
            text(&editor).ends_with(&format!("b\n{kept}c\n")),
            "{command}"
        );
        assert_eq!(echo(&editor), NONE_LEFT, "{command}");
        assert!(
            !editor.current().1.smerge(),
            "{command}: off once none is left"
        );
    }
}

#[test]
fn a_two_way_conflict_has_no_base_to_keep_and_a_marker_no_side() {
    let mut editor = editor_with(&two());
    editor.current_mut().0.selections = SelectionSet::new(line_start(&editor, 2));
    assert_eq!(
        run(&mut editor, "smerge-keep-base", Args::NONE).0,
        Err("This conflict has no base".to_owned())
    );
    editor.current_mut().0.selections = SelectionSet::new(line_start(&editor, 3));
    assert_eq!(
        run(&mut editor, "smerge-keep-current", Args::NONE).0,
        Err("Point is on a marker, not on a side".to_owned())
    );
    editor.current_mut().0.selections = SelectionSet::new(0);
    assert_eq!(
        run(&mut editor, "smerge-keep-upper", Args::NONE).0,
        Err("No conflict here".to_owned())
    );
    assert_eq!(text(&editor), two(), "nothing changed");
}

#[test]
fn every_cursor_keeps_its_own_conflict_once_as_one_edit() {
    let mut editor = editor_with(&two());
    let parts = [2, 4, 10]
        .map(|row| Selection::at(line_start(&editor, row)))
        .to_vec();
    editor.current_mut().0.selections = SelectionSet::from_parts(parts, 0).unwrap();
    assert_eq!(
        run(&mut editor, "smerge-keep-current", Args::NONE).0,
        Ok(())
    );
    // The first two cursors share the first conflict, whose side the first is on; the third is
    // on the second's base.
    assert_eq!(text(&editor), "a\nours 1\nb\nbase 2\nc\n");
    assert_eq!(echo(&editor), NONE_LEFT);
    editor.undo().unwrap();
    assert_eq!(text(&editor), two(), "one undo");
}

#[test]
fn two_conflicts_combine_and_the_scan_finds_the_joined_one() {
    let (l, m, g) = (mark('<'), mark('='), mark('>'));
    let lines = format!("{l} A\na\n{m}\nb\n{g} B\nmid\n{l} A\nc\n{m}\nd\n{g} B\n");
    let mut editor = editor_with(&lines);
    assert_eq!(
        run(&mut editor, "smerge-combine-with-next", Args::NONE).0,
        Ok(())
    );
    assert_eq!(
        text(&editor),
        format!("{l} A\na\nmid\nc\n{m}\nb\nmid\nd\n{g} B\n")
    );
    scan(&mut editor);
    assert_eq!(editor.current().1.conflicts().len(), 1);
    assert_eq!(run(&mut editor, "smerge-keep-lower", Args::NONE).0, Ok(()));
    assert_eq!(text(&editor), "b\nmid\nd\n");
}

#[test]
fn the_mode_turns_off_and_on_by_hand_and_finds_its_conflicts_again() {
    let mut editor = editor_with(&two());
    assert_eq!(run(&mut editor, "smerge-mode", Args::NONE).0, Ok(()));
    assert!(!editor.current().1.smerge());
    assert_eq!(echo(&editor), "SMerge mode disabled");
    // A text with no list: turned on, the scan finds them.
    let mut plain = Editor::with_buffer(Buffer::from_text("b.rs", &two()));
    assert_eq!(run(&mut plain, "smerge-mode", Args::numeric(1)).0, Ok(()));
    scan(&mut plain);
    assert!(plain.current().1.smerge());
    assert_eq!(plain.current().1.conflicts().len(), 2);
}
