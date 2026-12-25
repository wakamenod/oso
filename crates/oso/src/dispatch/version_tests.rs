//! `M-.` and `M-?` in a version of a file shown read-only, as a review's side, which no language
//! server follows, through the [`Dispatcher`] (ADR 0321, "A tied worktree's file"): they ask the
//! host, which says why nothing is found, rather than being undefined.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU; these run on every OS with no
//! window.

use oso_core::buffer::Mode;
use oso_core::editor::{Editor, ServerRequest};

use super::Dispatcher;
use super::lsp_tests::send;

/// A version of a file shown read-only, as a review's side, which no server follows, keeps
/// `M-.` and `M-?`, so that the host says why they find nothing rather than that they are
/// undefined; a buffer of oso's own of no language keeps neither (ADR 0321, "A tied worktree's
/// file").
#[test]
fn m_dot_and_m_question_ask_in_a_read_only_version_of_a_file() {
    let mut editor = Editor::default();
    let side = editor.add_side_buffer("*new: a.rs \u{b7} pull request #7*", Mode::Rust);
    editor.set_internal_text(side, "fn a() {}\n");
    let window = editor.window().id();
    editor.show_in(window, side);
    let mut d = Dispatcher::new();
    send(&mut d, &mut editor, "M-.");
    assert!(matches!(
        editor.take_server_requests().as_slice(),
        [ServerRequest::Definition(at)] if at.buffer == side
    ));
    send(&mut d, &mut editor, "M-?");
    assert!(matches!(
        editor.take_server_requests().as_slice(),
        [ServerRequest::References(at)] if at.buffer == side
    ));
    // A library's class has its server's mark, and so all of the server's keys (ADR 0356).
    let ready = Some(oso_core::buffer::ServerMark::Ready);
    editor.buffer_mut(side).unwrap().set_server(ready);
    send(&mut d, &mut editor, "C-c C-d");
    assert!(matches!(
        editor.take_server_requests().as_slice(),
        [ServerRequest::Describe(at)] if at.buffer == side
    ));
    editor.buffer_mut(side).unwrap().set_server(None);
    // Of no language: nothing is asked.
    let plain = editor.add_side_buffer("*new: a.bin \u{b7} pull request #7*", Mode::Fundamental);
    editor.set_internal_text(plain, "x\n");
    editor.show_in(window, plain);
    send(&mut d, &mut editor, "M-.");
    assert!(editor.take_server_requests().is_empty());
}
