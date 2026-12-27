//! Tests of what is asked and said about a run's unsaved files (ADR 0361).
//!
//! Must not depend on: the UI thread or files.

use std::path::{Path, PathBuf};

use oso_core::buffer::{Buffer, BufferId};
use oso_core::editor::Editor;

use super::{not_saved, question};

fn open(editor: &mut Editor, path: &str) -> BufferId {
    editor.add_buffer(Buffer::visiting(PathBuf::from(path)))
}

#[test]
fn one_file_is_named_and_more_are_counted() {
    let mut editor = Editor::default();
    let root = Path::new("/work/shop");
    let one = open(&mut editor, "/work/shop/src/a.rs");
    let two = open(&mut editor, "/work/shop/src/b.rs");
    assert_eq!(
        question(&editor, root, &[one]),
        "Save src/a.rs before the run?"
    );
    assert_eq!(
        question(&editor, root, &[one, two]),
        "Save 2 unsaved files before the run?"
    );
}

#[test]
fn what_was_not_saved_is_named_one_changed_on_disk_first() {
    let mut editor = Editor::default();
    let root = Path::new("/work/shop");
    let ids = ["a", "b", "c"].map(|name| open(&mut editor, &format!("/work/shop/{name}.rs")));
    let said = |editor: &Editor, ids: &[BufferId]| not_saved(editor, root, ids);
    assert_eq!(said(&editor, &ids[..1]), "Not run: a.rs was not saved");
    assert_eq!(
        said(&editor, &ids[..2]),
        "Not run: a.rs and 1 more file were not saved"
    );
    editor.file_changed_on_disk(ids[1]);
    assert_eq!(
        said(&editor, &ids),
        "Not run: b.rs and 2 more files were not saved: changed on disk, see C-x s"
    );
}
