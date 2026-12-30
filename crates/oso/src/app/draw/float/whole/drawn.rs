//! What a person reads in a prompt whose one row they agree to by `RET` (ADR 0361): a check for the tests of such prompts.
//!
//! Must not depend on: what a row runs; it is given what must be read.

use std::sync::Arc;

use oso_core::buffer::Buffer;
use oso_core::complete::Candidate;
use oso_core::editor::Editor;
use oso_core::minibuffer::Kind;
use oso_core::window::ViewSize;

use super::super::{Parts, Screen};

/// The lines that a prompt with `rows` draws below its answer, in a window of `columns`.
fn drawn(rows: Arc<[Candidate]>, columns: usize) -> Vec<String> {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", ""));
    editor.set_view_size(ViewSize::new(40, columns));
    let prompt = Kind::Complete { history: "compile" };
    let prompt = editor.open_prompt("Run in ~/src/shop: ", prompt).unwrap();
    assert!(editor.list_under_text(prompt, rows, true));
    let parts = Parts::of(&editor, &Screen::default()).expect("a prompt is open");
    let (rows, ..) = parts.list_spans(true);
    (rows.iter())
        .map(|row| row.iter().map(|span| span.text).collect())
        .collect()
}

/// The person agrees to what the prompt shows. So the whole `command` of its one row and the `note` beside it are
/// drawn, not only in the row's data: neither hides the other.
#[track_caller]
pub(in crate::app) fn is_drawn_whole(rows: &Arc<[Candidate]>, (command, note): (&str, &str)) {
    for columns in [50, 80, 120, 240] {
        let lines = drawn(Arc::clone(rows), columns);
        let (mut read, mut said) = (lines[0].clone(), String::new());
        for line in &lines[1..] {
            match line.strip_prefix("    ") {
                Some(more) => read.push_str(more),
                None => said.push_str(line.strip_prefix("  ").unwrap()),
            }
        }
        if let [line] = &lines[..] {
            let start = line.strip_suffix(note).expect("what is said of it");
            (read, said) = (start.trim_end().to_owned(), note.to_owned());
        }
        assert_eq!((&*read, &*said), (command, note), "{columns}");
    }
}
