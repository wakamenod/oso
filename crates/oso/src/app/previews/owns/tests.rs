//! Tests of what is known of a listed file's annotations, for a file that was opened through a link
//! (ADR 0360).
//!
//! Must not depend on: threads or the file system: the paths need not exist.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Duration;

use oso_core::buffer::{Baseline, Buffer, Mode};
use oso_core::editor::Editor;
use oso_syntax::{Document, Highlighted, Language, Queries};

use super::Owns;
use crate::app::previews::own::Classes;

const CODE: &str = "package a\n@Preview(\"Small\") annotation class Cards\n@Cards fun F() {}\n";
const REAL: &str = "/real/app/A.kt";

/// The file at [`REAL`], opened as `/link/app/A.kt`, with its definitions.
fn opened() -> Buffer {
    let mut file = Buffer::visiting(PathBuf::from("/link/app/A.kt"));
    file.set_baseline(Baseline {
        location: PathBuf::from(REAL),
        file: None,
    });
    file.set_mode(Mode::Kotlin);
    file
}

fn classes(text: &str) -> Classes {
    let text = oso_core::rope::Rope::from(text);
    let mut document = Document::new(Language::Kotlin, text.clone());
    let slice = Duration::from_secs(60);
    let done = document.highlight(
        &mut Queries::new(),
        &[],
        slice,
        oso_platform::thread_time::now,
    );
    assert!(matches!(done, Highlighted::Done));
    Classes::of(&text, document.defuns())
}

/// The search finds the file where it really is. Taken for another file, its annotation would be
/// defined twice, and stand for nothing.
#[test]
fn a_file_opened_through_a_link_is_not_another_one_with_the_same_annotations() {
    let editor = Editor::with_buffer(opened());
    let id = editor.window().buffer();
    let file = editor.buffer(id);
    let mut owns = Owns {
        here: classes(CODE),
        written: BTreeSet::from(["Cards".to_owned()]),
        ..Owns::default()
    };
    let (_, found) = owns
        .found
        .insert((PathBuf::from("/real"), Default::default()));
    found.put(PathBuf::from(REAL), classes(CODE));
    owns.resolve(file);
    let names = owns.previews.own.get("Cards").cloned();
    assert_eq!(names, Some(vec![Some("Small".to_owned())]));
    // Its save is read again in the place of what was found.
    owns.saved(file.unwrap());
    assert_eq!(owns.changed, BTreeSet::from([PathBuf::from(REAL)]));
}
