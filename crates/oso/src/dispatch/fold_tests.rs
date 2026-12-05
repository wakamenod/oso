//! Scenario tests of commands that read buffer lines on a folded buffer (ADR 0229): they go
//! where Emacs's go, by the buffer's lines, folds or not.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU.

use oso_core::buffer::Buffer;
use oso_core::diagnostic::{Diagnostics, New, Severity, Tags};
use oso_core::editor::Editor;
use oso_core::selection::SelectionSet;
use oso_core::window::ViewSize;

use super::Dispatcher;
use super::motion_tests::{cursors, send};

fn on(text: &str) -> (Dispatcher, Editor) {
    let mut editor = Editor::with_buffer(Buffer::from_text("notes.txt", text));
    editor.set_view_size(ViewSize::new(10, 60));
    (Dispatcher::new(), editor)
}

fn fold(editor: &mut Editor, range: std::ops::Range<usize>) {
    let id = editor.window().buffer();
    assert!(editor.fold(id, range, " ▼"));
}

#[test]
fn goto_line_counts_the_lines_a_fold_hides() {
    let (mut d, mut editor) = on("* A\nbody1\nbody2\n* B\nb\n");
    fold(&mut editor, 3..15);
    send(&mut d, &mut editor, "M-g g 4 RET");
    assert_eq!(cursors(&editor), ["* A\nbody1\nbody2\n".len()]);
    send(&mut d, &mut editor, "M-g g 5 RET");
    assert_eq!(cursors(&editor), ["* A\nbody1\nbody2\n* B\n".len()]);
}

#[test]
fn m_g_n_goes_to_a_diagnostic_past_a_fold() {
    let text = "* A\nbody1\nbody2\n* B err\n";
    let (mut d, mut editor) = on(text);
    let id = editor.window().buffer();
    let at = text.find("err").unwrap();
    let buffer = editor.buffer_mut(id).unwrap();
    buffer.set_followed(true);
    buffer.set_server(Some(oso_core::buffer::ServerMark::Ready));
    let new = New {
        range: at..at + 3,
        severity: Severity::Error,
        tags: Tags::default(),
        source: "",
        code: "",
        message: "m",
    };
    let revision = buffer.revision();
    assert!(buffer.take_diagnostics(revision, Diagnostics::new("fake", [new], text.len())));
    fold(&mut editor, 3..15);
    send(&mut d, &mut editor, "M-g n");
    assert_eq!(cursors(&editor), [at]);
}

/// From text after a fold, on its heading's row, paragraphs are found by buffer lines, as
/// they are with no fold.
#[test]
fn paragraphs_are_of_buffer_lines_under_a_fold() {
    let text = "p\n\n* A\nbody\nmore\n\nq\n";
    let from = text.find("re\n").unwrap();
    let ends = |folded: bool| {
        let (mut d, mut editor) = on(text);
        if folded {
            fold(&mut editor, 5..from);
        }
        let mut out = Vec::new();
        for keys in ["M-{", "M-}"] {
            editor.current_mut().0.selections = SelectionSet::new(from);
            send(&mut d, &mut editor, keys);
            out.extend(cursors(&editor));
        }
        out
    };
    assert_eq!(ends(true), ends(false));
}
