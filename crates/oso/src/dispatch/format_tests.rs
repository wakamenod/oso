//! A format's keys through the dispatcher (ADR 0192, step 5): `M-x lsp-format-buffer` asks the
//! host for the buffer shown, a buffer that may hold secrets asks nothing, `C-g` stops a format
//! that waits, and the agent runs none of it.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU; these run on every OS with no
//! window.

use std::path::PathBuf;

use oso_core::buffer::{Buffer, ServerMark};
use oso_core::editor::{Editor, ServerRequest, Status};

use super::Dispatcher;
use super::lsp_tests::{followed, send};

fn typed(name: &str) -> String {
    let keys: Vec<String> = name.chars().map(String::from).collect();
    keys.join(" ")
}

#[test]
fn m_x_lsp_format_buffer_asks_the_host_to_format_the_buffer_shown() {
    let (mut d, mut editor) = followed(Some(ServerMark::Ready));
    let shown = editor.window().buffer();
    send(
        &mut d,
        &mut editor,
        &format!("M-x {} RET", typed("lsp-format-buffer")),
    );
    assert_eq!(
        editor.take_server_requests(),
        [ServerRequest::Format(shown)]
    );
}

#[test]
fn a_buffer_that_may_hold_secrets_is_never_formatted() {
    let path = PathBuf::from("/test/.env");
    let mut secret = Buffer::visiting(path.clone());
    secret.judge_secret(Some(&[path]));
    secret.finish_empty();
    let mut editor = Editor::with_buffer(secret);
    let mut d = Dispatcher::new();
    send(
        &mut d,
        &mut editor,
        &format!("M-x {} RET", typed("lsp-format-buffer")),
    );
    assert!(editor.take_server_requests().is_empty());
    let mut status = Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    assert_eq!(status.echo, "No server for a buffer that may hold secrets");
}

#[test]
fn c_g_stops_a_format_only_while_one_waits() {
    let (mut d, mut editor) = followed(Some(ServerMark::Ready));
    send(&mut d, &mut editor, "C-g");
    assert!(editor.take_server_requests().is_empty(), "none waits");
    d.set_format_waits(true);
    send(&mut d, &mut editor, "C-g");
    assert_eq!(editor.take_server_requests(), [ServerRequest::CancelFormat]);
    d.set_format_waits(false);
    send(&mut d, &mut editor, "C-g");
    assert!(editor.take_server_requests().is_empty());
}

/// ADR 0347, step 6.
#[test]
fn c_g_stops_the_wait_for_code_actions_only_while_there_is_one() {
    let (mut d, mut editor) = followed(Some(ServerMark::Ready));
    d.set_code_actions_wait(true);
    send(&mut d, &mut editor, "C-g");
    let stop = ServerRequest::CancelCodeActions;
    assert_eq!(editor.take_server_requests(), [stop]);
    d.set_code_actions_wait(false);
    send(&mut d, &mut editor, "C-g");
    assert!(editor.take_server_requests().is_empty());
}

/// ADR 0346, step 6.
#[test]
fn c_g_stops_the_binding_of_an_xcode_project_only_while_one_waits() {
    use oso_core::editor::XcodeRequest;
    let (mut d, mut editor) = followed(Some(ServerMark::Ready));
    d.set_binding_waits(true);
    send(&mut d, &mut editor, "C-g");
    let stop = ServerRequest::Xcode(XcodeRequest::Stop);
    assert_eq!(editor.take_server_requests(), [stop]);
    d.set_binding_waits(false);
    send(&mut d, &mut editor, "C-g");
    assert!(editor.take_server_requests().is_empty());
}

#[test]
fn the_agent_formats_nothing() {
    use super::args::Given;
    use oso_core::command::Reach;
    let (mut d, mut editor) = followed(Some(ServerMark::Ready));
    for reach in [Reach::Look, Reach::Change] {
        let ran = d.run_for_agent(&mut editor, "lsp-format-buffer", Given::Nothing, reach);
        assert!(ran.is_err() || ran.is_ok_and(|(_, done)| done.is_err()));
    }
    assert!(editor.take_server_requests().is_empty());
}
