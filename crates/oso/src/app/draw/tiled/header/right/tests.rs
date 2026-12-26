//! Tests of a header's right group: a language server that starts.
//!
//! Must not depend on: the window or the renderer; a status's layout is read.

use oso_core::buffer::Buffer;
use oso_core::editor::{Editor, ServerFace, Status};
use oso_core::frame::FrameSize;
use oso_render::Face;

use super::super::header;

/// A server that starts is fainter than one that runs, and as wide (ADR 0354).
#[test]
fn a_server_that_starts_is_fainter_than_one_that_runs() {
    let mut editor = Editor::with_buffer(Buffer::from_text("main.txt", "text\n"));
    editor.set_frame_size(FrameSize {
        rows: 10,
        columns: 80,
    });
    let mut status = Status::default();
    editor.drawn_status_into(editor.window().id(), &mut status);
    status.lsp = "lsp".to_owned();
    let mut texts = Vec::new();
    for (state, face) in [
        (ServerFace::Dim, Face::HeaderFaint),
        (ServerFace::Plain, Face::Prompt),
        (ServerFace::Warning, Face::Warning),
    ] {
        status.lsp_face = state;
        let laid = header(&status, (None, false, None), (80, None, None));
        let server = laid.spans.iter().find(|span| span.text == "lsp");
        assert_eq!(server.map(|span| span.face), Some(face), "{state:?}");
        texts.push(laid.spans.iter().map(|span| span.text).collect::<String>());
    }
    assert!(texts[0].ends_with("  lsp  1:0 "), "{:?}", texts[0]);
    assert!(texts.iter().all(|text| *text == texts[0]), "{texts:?}");
}
