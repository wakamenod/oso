//! enghi's capture through the [`Dispatcher`] (ADR 0191, step 4, E2): `C-c n c` reads a line
//! and asks the host to capture it, tidied unless a buffer that may hold secrets was shown
//! while it was typed, and the key is undefined while enghi is not set up.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU.

use std::path::PathBuf;
use std::sync::Arc;

use oso_core::buffer::Buffer;
use oso_core::editor::{Editor, EnghiRequest};

use super::Dispatcher;
use super::motion_tests::send;

fn notes() -> Editor {
    Editor::with_buffer(Buffer::from_text("notes.txt", "abc\n"))
}

/// A buffer that may hold secrets.
fn secret() -> Buffer {
    let path = PathBuf::from("/test/.env");
    let mut secret = Buffer::visiting(path.clone());
    secret.judge_secret(Some(&[path]));
    secret.finish_empty();
    secret
}

/// Captures `m i l k` in `editor`, after `meanwhile` with the prompt open.
fn capture(editor: &mut Editor, meanwhile: impl FnOnce(&mut Editor)) -> Vec<EnghiRequest> {
    let mut d = Dispatcher::new();
    send(&mut d, editor, "C-c n c");
    assert!(editor.prompt().is_some(), "the capture's prompt");
    meanwhile(editor);
    send(&mut d, editor, "m i l k RET");
    assert!(editor.prompt().is_none());
    editor.take_enghi_requests()
}

fn milk(tidy: bool) -> Vec<EnghiRequest> {
    vec![EnghiRequest::Capture {
        text: "milk".into(),
        tidy,
    }]
}

#[test]
fn c_c_n_c_captures_the_line_and_has_it_tidied() {
    assert_eq!(capture(&mut notes(), |_| {}), milk(true));
}

#[test]
fn a_capture_typed_around_a_secret_is_not_tidied() {
    assert_eq!(
        capture(&mut Editor::with_buffer(secret()), |_| {}),
        milk(false)
    );
    // Shown beneath while it was typed, and gone again.
    let shown_meanwhile = capture(&mut notes(), |editor| {
        let plain = editor.tiled().0.buffer();
        let secret = editor.add_buffer(secret());
        editor.show(secret);
        editor.show(plain);
    });
    assert_eq!(shown_meanwhile, milk(false));
}

#[test]
fn c_c_n_c_is_undefined_while_enghi_is_not_set_up() {
    let mut editor = notes();
    editor.set_hidden_commands(Arc::from(&crate::commands::enghi::HIDDEN[..]));
    let mut d = Dispatcher::new();
    send(&mut d, &mut editor, "C-c n c");
    assert!(editor.prompt().is_none());
    assert!(editor.take_enghi_requests().is_empty());
}
