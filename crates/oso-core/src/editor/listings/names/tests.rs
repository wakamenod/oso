//! Tests of editing a listing's names (ADR 0134, "Editing names").
//!
//! Must not depend on: the host's threads or files.

use std::path::PathBuf;

use super::{EditedName, NameField};
use crate::buffer::{BufferId, EditError, ReadOnly, Replacement};
use crate::editor::{Editor, Listing, ListingShown};
use crate::load::decode_all;
use crate::syntax::{Highlight, Highlights};

const TEXT: &str = "  /tmp/d:\n  drwx  .\n  -rw-  notes.md\n  -rw-  plan.md\n";

/// A listing of `TEXT` with `notes.md` and `plan.md` editable, from column 8.
fn editing() -> (Editor, BufferId) {
    let mut editor = Editor::default();
    let id = editor.add_listing(PathBuf::from("/tmp/d"));
    editor.show(id);
    let mut highlights = Highlights::new(TEXT.len());
    let plan = TEXT.find("plan").unwrap();
    highlights.replace(plan..plan + 7, [(7, Some(Highlight::DiredDirectory))]);
    let shown = ListingShown {
        record: Listing {
            directory: PathBuf::from("/tmp/d"),
            header_lines: 1,
            name_column: 8,
            rows: 3,
            details: true,
            ..Listing::default()
        },
        highlights,
        resolved: Some(vec![PathBuf::from("/tmp/d")]),
        line: 2,
        lines: Vec::new(),
    };
    let text = decode_all(TEXT.as_bytes(), Default::default());
    assert!(editor.set_listing_text(id, text, shown).is_none());
    let fields = [
        NameField {
            line: 2,
            len: 8,
            target: None,
        },
        NameField {
            line: 3,
            len: 7,
            target: None,
        },
    ];
    assert!(editor.edit_listing_names(id, &fields));
    (editor, id)
}

fn edit(
    editor: &mut Editor,
    id: BufferId,
    at: usize,
    len: usize,
    text: &str,
) -> Result<(), EditError> {
    editor.apply_edits(
        id,
        &[Replacement {
            range: at..at + len,
            text,
        }],
    )
}

fn text(editor: &Editor, id: BufferId) -> String {
    editor.buffer(id).unwrap().text().to_string()
}

#[test]
fn only_the_names_take_typing_and_their_faces_stay() {
    let (mut editor, id) = editing();
    assert!(editor.listing_names_editing(id));
    let mut status = crate::editor::Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    assert!(
        status.modeline().contains("Editable Dired"),
        "{}",
        status.modeline()
    );
    let notes = TEXT.find("notes").unwrap();
    edit(&mut editor, id, notes, 5, "todo").unwrap();
    assert_eq!(
        editor.listing_names_edited(id),
        vec![EditedName {
            line: 2,
            name: Some("todo.md".to_owned()),
            target: None,
        }]
    );
    let refused = edit(&mut editor, id, 2, 1, "x");
    assert_eq!(refused, Err(EditError::ReadOnly(ReadOnly::Field)));
    assert_eq!(refused.unwrap_err().to_string(), "Text is read-only");
    let refused = edit(&mut editor, id, notes, 0, "a\n");
    assert_eq!(refused, Err(EditError::ReadOnly(ReadOnly::Field)));
    let now = text(&editor, id);
    let plan = now.find("plan").unwrap();
    let highlights = editor.buffer(id).unwrap().highlights().expect("highlights");
    assert_eq!(highlights.at(plan), Some(Highlight::DiredDirectory));
}

#[test]
fn undo_takes_back_a_name_and_abort_gives_every_one_back() {
    let (mut editor, id) = editing();
    let notes = TEXT.find("notes").unwrap();
    edit(&mut editor, id, notes, 5, "todo").unwrap();
    editor.undo().unwrap();
    assert_eq!(text(&editor, id), TEXT);
    edit(&mut editor, id, notes, 5, "todo").unwrap();
    let plan = text(&editor, id).find("plan").unwrap();
    edit(&mut editor, id, plan, 4, "goals").unwrap();
    assert_eq!(editor.listing_names_edited(id).len(), 2);
    editor.end_listing_names(id, true);
    assert_eq!(text(&editor, id), TEXT);
    assert!(!editor.listing_names_editing(id));
    assert_eq!(editor.undo(), Err(EditError::ReadOnly(ReadOnly::Internal)));
    assert!(editor.listing_names_edited(id).is_empty());
}

#[test]
fn a_listing_is_edited_once_and_its_new_text_waits_meanwhile() {
    let (mut editor, id) = editing();
    assert!(!editor.edit_listing_names(id, &[]), "already");
    let scratch = editor.add_internal_buffer("*x*", crate::buffer::Mode::Fundamental);
    assert!(!editor.edit_listing_names(scratch, &[]), "no listing");
    let shown = ListingShown {
        record: Listing::default(),
        highlights: Highlights::new(3),
        resolved: None,
        line: 0,
        lines: Vec::new(),
    };
    let given = editor.set_listing_text(id, decode_all(b"new", Default::default()), shown);
    assert!(given.is_some(), "the host's text is given back");
    assert_eq!(text(&editor, id), TEXT);
}
