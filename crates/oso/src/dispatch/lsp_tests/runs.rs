//! Scenario tests of `M-g n` and `M-g p` after a run (ADR 0361): they go by its errors if it
//! failed, else by the diagnostics.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU.

use oso_core::buffer::ServerMark;
use oso_core::editor::{RunPlace, RunRequest, RunSeverity, RunText};

use super::{cursor, followed, send};

#[test]
fn m_g_n_goes_by_a_failed_run_s_errors_until_the_run_is_let_go() {
    let (mut d, mut editor) = followed(Some(ServerMark::Ready));
    let buffer = editor.window().buffer();
    let root = editor.run_root(buffer);
    let run = editor.begin_run(&root, &root, "make", false);
    let place = RunPlace {
        range: Some(0..3),
        severity: RunSeverity::Error,
        path: "a.c".into(),
        directory: None,
        trace: None,
        line: 1,
        column: None,
    };
    let text = RunText {
        text: "a.c:1: error\n".into(),
        places: vec![place],
        words: Vec::new(),
    };
    editor.append_run_text(run, text);
    editor.end_run(run, true);
    for (keys, count) in [
        ("M-g n", 1),
        ("M-g M-n", 1),
        ("M-g p", -1),
        ("C-u 3 M-g M-p", -3),
    ] {
        send(&mut d, &mut editor, keys);
        let step = RunRequest::Step { buffer, count };
        assert_eq!(editor.take_run_requests(), [step], "{keys}");
        assert_eq!(cursor(&editor), 0);
    }
    editor.let_run_go(run);
    send(&mut d, &mut editor, "M-g n");
    assert!(editor.take_run_requests().is_empty());
    assert_eq!(cursor(&editor), 4);
}
