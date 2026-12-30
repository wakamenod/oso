//! Tests of a buffer whose language its file's name changes, with the mode the same (ADR 0378).
//!
//! Must not depend on: the event loop; these call the glue and a document directly.

use std::ops::Range;
use std::path::Path;
use std::time::Duration;

use oso_core::buffer::{BufferId, FileStamp};
use oso_core::display_map::TabWidth;
use oso_core::editor::{Editor, ReloadOutcome};
use oso_core::load::decode_all;
use oso_core::rope::Rope;
use oso_core::syntax::Highlight;
use oso_syntax::{Document, Highlighted, Language, Queries};

use super::Syntax;
use super::tests::{edit, editor_with, visited};

/// The runs of the current buffer once `jobs` of `syntax` are done, in one document as a thread has it.
fn coloured(syntax: &mut Syntax, editor: &Editor, document: &mut Option<Document>) -> Runs {
    for job in syntax.orders(editor).jobs {
        match (document.as_mut(), job.edits) {
            (Some(document), Some(edits)) => document.edit(&edits, &job.text),
            _ => *document = Some(Document::new(job.language, job.text)),
        }
    }
    whole(document.as_mut().unwrap())
}

type Runs = Vec<(Range<usize>, Option<Highlight>)>;

fn whole(document: &mut Document) -> Runs {
    let mut queries = Queries::new();
    let long = Duration::from_secs(60);
    assert_eq!(
        document.highlight(&mut queries, &[], long, || None),
        Highlighted::Done
    );
    document.highlights().runs(0..usize::MAX).collect()
}

/// Buffer `id` was written to `to`, and visits it.
fn save_as(editor: &mut Editor, id: BufferId, to: &Path) {
    let content = editor.buffer(id).unwrap().content_id();
    let stamp = FileStamp {
        modified: std::time::SystemTime::UNIX_EPOCH,
        len: 0,
        mode: 0o644,
        identity: None,
    };
    let to = to.to_path_buf();
    editor.written_elsewhere(id, to.clone(), content, to.clone(), stamp, |buffer| {
        buffer.judge_secret(Some(&[to]));
    });
}

/// OCaml's two grammars are one mode, so a new name alone changes the language (ADR 0378).
#[test]
fn a_file_that_becomes_an_interface_starts_over_and_stays_one() {
    const TEXT: &str = "include S with type t := t\nval f : t\n";
    let fresh = |text: &Rope| whole(&mut Document::new(Language::OcamlInterface, text.clone()));
    for moved in [false, true] {
        let (ml, mli) = (Path::new("/p/tide.ml"), Path::new("/p/tide.mli"));
        let (mut editor, id) = editor_with(visited("/p/tide.ml", TEXT));
        let mut syntax = Syntax::default();
        let mut document = None;
        let before = coloured(&mut syntax, &editor, &mut document);
        assert_ne!(before, fresh(editor.buffer(id).unwrap().text()));
        if moved {
            editor.file_moved(ml, mli);
        } else {
            save_as(&mut editor, id, mli);
        }
        let mut check = |editor: &Editor| {
            let now = coloured(&mut syntax, editor, &mut document);
            assert_eq!(now, fresh(editor.buffer(id).unwrap().text()), "{moved}");
        };
        check(&editor);
        edit(&mut editor, id, 0, "open M\n");
        check(&editor);
        editor.undo().unwrap();
        check(&editor);
        // Its file has another text by now.
        let buffer = editor.buffer(id).unwrap();
        let text = format!("open N\n{TEXT}val g : t\n");
        let reloaded =
            decode_all(text.as_bytes(), TabWidth::default()).compared_with(&buffer.text().clone());
        let from = buffer.content_id();
        assert_eq!(editor.revert(id, reloaded, from).0, ReloadOutcome::Reloaded);
        check(&editor);
        assert_eq!(editor.buffer(id).unwrap().text().to_string(), text);
    }
}
