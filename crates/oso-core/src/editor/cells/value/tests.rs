//! Tests of a table's field in a buffer of its own (ADR 0384, step 6): its value, written back as one undo step
//! with its quotes put right, where the cursor is then, what is refused, and the field that was open.
//!
//! Must not depend on: `command` or `keymap`; the dispatcher's calls are written out here.

use proptest::prelude::*;

use super::*;
use crate::buffer::{Mode, Replacement};
use crate::csv::Separator;
use crate::editor::edit_tests::{cursors, plain_edit, set_at, text};
use crate::window::{Screen, ViewSize};

/// An editor showing `marked` as a table, with a cursor at the `@` mark, which is taken out.
fn editor_at(marked: &str) -> (Editor, BufferId) {
    let at = marked.find('@').unwrap();
    let mut buffer = Buffer::from_text("a.csv", &marked.replace('@', ""));
    assert!(buffer.set_mode(Mode::Csv));
    assert!(buffer.choose_separator(Some(Separator::Comma)));
    let mut editor = Editor::with_buffer(buffer);
    editor.set_view_size(ViewSize::new(12, 80));
    editor.windows[0].selections = set_at(&[at]);
    editor.follow_cursor();
    let id = editor.window().buffer();
    (editor, id)
}

/// Runs `work` as a command, in its own undo group, and follows the cursor after it.
fn command<R>(editor: &mut Editor, work: impl FnOnce(&mut Editor) -> R) -> R {
    editor.begin_undo_group();
    let out = work(editor);
    editor.end_undo_group();
    editor.follow_cursor();
    out
}

fn open(editor: &mut Editor) -> BufferId {
    assert_eq!(command(editor, Editor::edit_field), Ok(()));
    editor.window().buffer()
}

/// Replaces the whole value with `value`, leaving the cursor at `at`.
fn write(editor: &mut Editor, value: &str, at: usize) {
    let id = editor.window().buffer();
    let edit = Replacement {
        range: 0..editor.current().1.text().len(),
        text: value,
    };
    command(editor, |editor| editor.apply_edits(id, &[edit])).unwrap();
    editor.windows[editor.selected].selections = set_at(&[at]);
}

fn write_back(editor: &mut Editor, close: bool) -> Result<(), FieldError> {
    command(editor, |editor| editor.write_back_field(close))
}

/// The table's text with an `@` at the cursor.
fn marked(editor: &Editor, id: BufferId) -> String {
    let mut text = text(editor, id);
    text.insert(cursors(editor.window())[0], '@');
    text
}

fn is_open(editor: &Editor) -> bool {
    let id = editor.tiled().0.id();
    editor.field_box(id, &mut Screen::default()).is_some()
}

#[test]
fn a_value_opens_without_its_quotes_and_goes_back_as_one_undo_step() {
    let (mut editor, id) = editor_at("name,note\ntea,\"say \"\"h@i\"\"\"\nx,y\n");
    let edit = open(&mut editor);
    assert_eq!(
        editor.buffer(edit).unwrap().name(),
        "*Field: a.csv note (2)*"
    );
    assert_eq!(text(&editor, edit), "say \"hi\"");
    assert_eq!(cursors(editor.window()), [6]);
    assert!(editor.buffer(edit).unwrap().wraps());
    write(&mut editor, "one, two\n\"three\"", 12);
    assert_eq!(write_back(&mut editor, true), Ok(()));
    let after = "name,note\ntea,\"one, two\n\"\"th@ree\"\"\"\nx,y\n";
    assert_eq!(marked(&editor, id), after);
    assert!(editor.buffer(edit).is_none());
    command(&mut editor, |editor| editor.undo()).unwrap();
    assert_eq!(
        text(&editor, id),
        "name,note\ntea,\"say \"\"hi\"\"\"\nx,y\n"
    );
}

/// The name of a column is the text's, and agents are told the names of buffers they may not read.
#[test]
fn a_withheld_table_s_column_is_named_by_its_number() {
    for (header, withheld, name) in [
        (true, false, "*Field: a.csv note (2)*"),
        (true, true, "*Field: a.csv column 2 (2)*"),
        (false, false, "*Field: a.csv column 2 (2)*"),
    ] {
        let (mut editor, id) = editor_at("name,note\ntea,h@ot\n");
        let buffer = editor.buffer_mut(id).unwrap();
        buffer.set_column_names(header);
        if withheld {
            buffer.withhold_from_agents();
        }
        let edit = open(&mut editor);
        let edit = editor.buffer(edit).unwrap();
        assert_eq!(edit.name(), name);
        assert_eq!(edit.withheld_from_agents(), withheld);
    }
}

#[test]
fn the_quotes_are_put_right() {
    for (before, value, after) in [
        ("a,b\n1,t@ea\n", "green tea", "a,b\n1,green tea\n"),
        ("a,b\n1,t@ea\n", "tea, green", "a,b\n1,\"tea, green\"\n"),
        ("a,b\n1,\"t@ea\"\n", "green", "a,b\n1,\"green\"\n"),
        ("a,b\n1,t@ea\n", "", "a,b\n1,\n"),
        ("a,b\n1,@\n", "x\ny", "a,b\n1,\"x\ny\"\n"),
        // Alone in its row an empty one needs them, or the row would be gone.
        ("a\nt@ea\nb\n", "", "a\n\"\"\nb\n"),
    ] {
        let (mut editor, id) = editor_at(before);
        open(&mut editor);
        write(&mut editor, value, 0);
        assert_eq!(write_back(&mut editor, true), Ok(()));
        assert_eq!(text(&editor, id), after, "{before:?}");
    }
}

/// A value's line breaks are not turned into the file's, whichever each has, and typing puts in the value's own, or
/// the file's where it has none.
#[test]
fn line_breaks_stay_as_they_are() {
    for (before, ending, value) in [
        ("a,b\r\n1,\"x@\ny\"\r\n", LineEnding::Lf, "x\ny"),
        ("a,b\n1,\"x@\r\ny\"\n", LineEnding::Crlf, "x\r\ny"),
        ("a,b\n1,\"x@\r\ny\nz\"\n", LineEnding::Crlf, "x\r\ny\nz"),
    ] {
        let (mut editor, id) = editor_at(before);
        let edit = open(&mut editor);
        assert_eq!(text(&editor, edit), value);
        assert_eq!(editor.buffer(edit).unwrap().file_info().line_ending, ending);
        plain_edit(&mut editor, edit, 0..1, "w");
        assert_eq!(write_back(&mut editor, true), Ok(()));
        let after = before.replace('@', "").replace("\"x", "\"w");
        assert_eq!(text(&editor, id), after);
    }
    let bytes = b"a,b\r\n1,tea\r\n";
    let (mut editor, id) = editor_at("a,b\r\n1,t@ea\r\n");
    editor
        .buffer_mut(id)
        .unwrap()
        .set_line_ending(LineEnding::Crlf);
    let edit = open(&mut editor);
    assert_eq!(bytes.len(), text(&editor, id).len());
    assert_eq!(
        editor.buffer(edit).unwrap().file_info().line_ending,
        LineEnding::Crlf
    );
}

#[test]
fn writing_back_and_staying_writes_again_from_what_it_wrote() {
    let (mut editor, id) = editor_at("a,b\n1,t@ea\n");
    let edit = open(&mut editor);
    for (value, after) in [("x,y", "a,b\n1,\"x,y\"\n"), ("x", "a,b\n1,\"x\"\n")] {
        write(&mut editor, value, 0);
        assert_eq!(write_back(&mut editor, false), Ok(()));
        assert_eq!(editor.window().buffer(), edit);
        assert_eq!(text(&editor, id), after);
        assert!(!editor.buffer(edit).unwrap().is_modified());
    }
}

/// Back in the table the cursor is at its place, and a long field is open if it was, or if it was written.
#[test]
fn coming_back_the_cursor_is_in_the_field_and_it_is_open_if_it_was_or_was_written() {
    let long = "x".repeat(70);
    let table = format!("name,n\n{}@{},1\n", &long[..50], &long[50..]);
    for (was_open, written, close, now_open) in [
        (false, false, true, false),
        (true, false, true, true),
        (false, true, true, true),
        (true, true, true, true),
        (false, true, false, false),
        (true, true, false, true),
    ] {
        let case = format!("{was_open} {written} {close}");
        let (mut editor, id) = editor_at(&table);
        if was_open {
            assert!(editor.toggle_field());
            editor.follow_cursor();
        }
        assert_eq!(is_open(&editor), was_open);
        let edit = open(&mut editor);
        assert!(!is_open(&editor), "{case}");
        if written {
            plain_edit(&mut editor, edit, 0..0, "a, ");
            editor.follow_cursor();
        }
        match close {
            true => assert_eq!(write_back(&mut editor, true), Ok(())),
            false => assert_eq!(command(&mut editor, Editor::drop_field), Ok(())),
        }
        assert_eq!(editor.window().buffer(), id);
        // Past the quote and what was put in.
        let moved = if written && close { 4 } else { 0 };
        assert_eq!(cursors(editor.window()), [7 + 50 + moved], "{case}");
        assert_eq!(is_open(&editor), now_open, "{case}");
    }
}

#[test]
fn a_field_follows_the_table_s_edits_and_refuses_once_it_changed() {
    let (mut editor, id) = editor_at("a,b\n1,t@ea\n");
    open(&mut editor);
    plain_edit(&mut editor, id, 0..0, "first\n");
    write(&mut editor, "x", 0);
    assert_eq!(write_back(&mut editor, false), Ok(()));
    assert_eq!(text(&editor, id), "first\na,b\n1,x\n");
    plain_edit(&mut editor, id, 12..13, "y");
    assert_eq!(write_back(&mut editor, true), Err(FieldError::Changed));
    assert_eq!(text(&editor, id), "first\na,b\n1,y\n");
}

#[test]
fn what_is_no_field_to_edit_is_refused_and_an_open_one_is_gone_to() {
    let (mut editor, _) = editor_at("a,b\n1,\"n@ot closed\n");
    assert_eq!(editor.edit_field(), Err(FieldError::Unclosed));
    assert_eq!(editor.write_back_field(true), Err(FieldError::NotLinked));
    assert_eq!(editor.drop_field(), Err(FieldError::NotLinked));
    let (mut editor, id) = editor_at("a,b\n1,t@ea\n");
    editor.windows[0].selections = set_at(&[1, 5]);
    assert_eq!(editor.edit_field(), Err(FieldError::SeveralCursors));
    editor.windows[0].selections = set_at(&[7]);
    let edit = open(&mut editor);
    assert_eq!(editor.edit_field(), Err(FieldError::NotInField), "no table");
    assert_eq!(editor.field_source(edit), Some(id));
    assert_eq!(editor.code_block_source(edit), None);
    editor.show(id);
    assert_eq!(open(&mut editor), edit);
    assert!(editor.buffer_mut(id).unwrap().choose_separator(None));
    editor.show(id);
    editor.kill_buffer(edit);
    assert_eq!(editor.edit_field(), Err(FieldError::NotInField));
}

proptest! {
    /// What was not changed is the same bytes after, odd quotes among them, and the cursor is where it was.
    #[test]
    fn an_unchanged_value_leaves_the_bytes(
        field in "(\"([a茶,\r\n]|\"\"){0,8}\"[ab]{0,2}|[a\"茶]{1,6})",
        at in 0usize..30,
    ) {
        prop_assume!(read_value(&field, 0).is_some());
        let at = (0..=at.min(field.len())).rev().find(|&at| field.is_char_boundary(at)).unwrap();
        let (before, after) = field.split_at(at);
        let (mut editor, id) = editor_at(&format!("x,{before}@{after},y\n"));
        let whole = text(&editor, id);
        open(&mut editor);
        let value = text(&editor, editor.window().buffer());
        prop_assert_eq!(write_back(&mut editor, true), Ok(()));
        prop_assert_eq!(text(&editor, id), whole);
        // And again from there, at the same place of the value.
        let place = cursors(editor.window())[0];
        open(&mut editor);
        prop_assert_eq!(text(&editor, editor.window().buffer()), value);
        prop_assert_eq!(write_back(&mut editor, true), Ok(()));
        prop_assert_eq!(cursors(editor.window()), [place]);
    }

    /// Any value written is read back as it is, and the rest of the table is the same bytes.
    #[test]
    fn a_value_written_back_is_that_value(
        field in "(\"([a茶,\n]|\"\"){0,5}\"|[a茶]{0,4})",
        value in "[a茶 \",\t\r\n]{0,10}",
    ) {
        let (mut editor, id) = editor_at(&format!("x,@{field},y\nz,1,2\n"));
        open(&mut editor);
        write(&mut editor, &value, 0);
        prop_assert_eq!(write_back(&mut editor, true), Ok(()));
        let now = text(&editor, id);
        prop_assert!(now.starts_with("x,") && now.ends_with(",y\nz,1,2\n"), "{}", now);
        open(&mut editor);
        prop_assert_eq!(text(&editor, editor.window().buffer()), value);
    }
}
