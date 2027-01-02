//! The tests of a file in Shift_JIS (ADR 0384, step 8): what its buffer shows, takes and refuses, and the cursors of a text
//! that was read too soon.
//!
//! Must not depend on: threads or the file system.

use super::reload_tests::{modified, path, reload, text, visiting};
use super::{Editor, ReloadOutcome, Status};
use crate::buffer::{Buffer, EditError, ReadOnly, Replacement};
use crate::decode::Encoding;
use crate::display_map::TabWidth;
use crate::load::{Builder, LoadSnapshot};
use crate::selection::{Selection, SelectionSet};
use crate::window::ViewSize;

/// `紅茶と緑茶` in Shift_JIS, a line of it.
const TEA: &[u8] = b"\x8d\x67\x92\x83\x82\xc6\x97\xce\x92\x83\r\n";

/// `bytes` read as a file is, in `encoding` or as they say.
fn read_as(bytes: &[u8], encoding: Option<Encoding>) -> LoadSnapshot {
    let mut builder = Builder::new(None, TabWidth::default()).reading(encoding);
    builder.push(bytes);
    builder.finish();
    builder.snapshot()
}

fn modeline(editor: &Editor) -> String {
    let mut status = Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    status.modeline().to_owned()
}

/// A file in Shift_JIS shows as text, which its modeline says, and takes neither edits nor a save (ADR 0384, step 8).
#[test]
fn a_file_in_shift_jis_is_text_and_read_only() {
    let mut buffer = Buffer::visiting(path());
    buffer.judge_secret(Some(&[path()]));
    buffer.apply_load(read_as(TEA, None));
    let mut editor = Editor::with_buffer(buffer);
    editor.set_view_size(ViewSize::new(5, 60));
    let id = editor.window().buffer();
    assert_eq!(text(&editor, id), "紅茶と緑茶\r\n");
    assert!(
        modeline(&editor).contains("Shift_JIS CRLF"),
        "{}",
        modeline(&editor)
    );
    assert_eq!(
        editor.buffer(id).unwrap().read_only(),
        Some(ReadOnly::Encoding)
    );
    let edit = Replacement {
        range: 0..0,
        text: "x",
    };
    let refused = EditError::ReadOnly(ReadOnly::Encoding);
    assert_eq!(editor.apply_edits(id, &[edit]), Err(refused));
    assert!(editor.start_save().is_err());
    // Read as UTF-8 it shows its bytes, and as the file is UTF-8 by then, it takes edits.
    let buffer = editor.buffer(id).unwrap();
    let (old, from) = (buffer.text().clone(), buffer.content_id());
    let again = read_as(TEA, Some(Encoding::Utf8)).compared_with(&old);
    assert_eq!(editor.reload(id, again, from).0, ReloadOutcome::Reloaded);
    assert!(modeline(&editor).contains("UTF-8 (invalid)"));
    assert_eq!(reload(&mut editor, id, "紅茶\n"), ReloadOutcome::Reloaded);
    assert!(modeline(&editor).contains("UTF-8 LF"));
    assert_eq!(editor.buffer(id).unwrap().read_only(), None);
}

/// A file that another program wrote anew in Shift_JIS is not taken in as an edit, which an undo and a save would
/// write back in UTF-8.
#[test]
fn a_file_turned_into_shift_jis_is_read_only_and_has_no_undo() {
    let (mut editor, id) = visiting("紅茶\n");
    let buffer = editor.buffer(id).unwrap();
    let (old, from) = (buffer.text().clone(), buffer.content_id());
    let again = read_as(TEA, None).compared_with(&old);
    assert_eq!(editor.reload(id, again, from).0, ReloadOutcome::Reloaded);
    assert_eq!(text(&editor, id), "紅茶と緑茶\r\n");
    assert_eq!(editor.undo(), Err(EditError::ReadOnly(ReadOnly::Encoding)));
    assert!(!modified(&editor, id));
}

/// Text that was read too soon goes again as the file turns out to be in Shift_JIS, and what stood in it, or past the
/// end of the shorter text, goes to where a cursor can be.
#[test]
fn cursors_stay_in_a_text_that_was_taken_back() {
    // Half-width katakana that are `é` in UTF-8, as the first read had them.
    let file = [
        b"a,".as_slice(),
        &b"\xc3\xa9".repeat(20),
        b"\n",
        &TEA.repeat(30),
    ]
    .concat();
    let part = {
        let mut builder = Builder::new(None, TabWidth::default()).reading(None);
        builder.push(&file[..42]);
        builder.snapshot()
    };
    assert_eq!(part.text().to_string(), format!("a,{}", "é".repeat(20)));
    for (cursor, mark) in [(42, 0), (4, 42), (6, 3), (0, 8)] {
        let mut buffer = Buffer::visiting(path());
        buffer.judge_secret(Some(&[path()]));
        buffer.apply_load(part.clone());
        let mut editor = Editor::with_buffer(buffer);
        editor.set_view_size(ViewSize::new(5, 20));
        let id = editor.window().buffer();
        let selection = Selection {
            mark: Some(mark),
            ..Selection::at(cursor)
        };
        let set = SelectionSet::from_parts(vec![selection], 0).unwrap();
        editor.current_mut().0.selections = set;
        editor
            .buffer_mut(id)
            .unwrap()
            .apply_load(read_as(&file, None));
        editor.loaded(id);
        editor.follow_cursor();
        let text = text(&editor, id);
        assert!(text.starts_with("a,ﾃｩﾃｩ") && text.ends_with("緑茶\r\n"));
        let now = editor.window().selections.primary();
        for at in [
            now.cursor,
            now.mark.unwrap(),
            editor.window().scroll().start,
        ] {
            assert!(text.is_char_boundary(at), "{at}");
        }
    }
}
