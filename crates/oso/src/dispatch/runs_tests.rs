//! Scenario tests of the keys of runs, through the [`Dispatcher`] (ADR 0361): the prompt and what
//! it asks the host, the menu on `C-c c`, and the keys of a run's buffer.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU; these run on every OS with no
//! window.

use std::path::Path;

use oso_core::editor::{Editor, RunRequest};

use super::motion_tests::{at, send};

fn prompt_label(editor: &Editor) -> Option<String> {
    editor.prompt().map(|prompt| prompt.label().to_owned())
}

#[test]
fn compile_s_prompt_says_where_it_runs_and_a_prefix_changes_it() {
    let (mut d, mut editor) = at("alpha\n", &[0]);
    let buffer = editor.window().buffer();
    editor.set_buffer_directory(buffer, "/work/shop/src".into());
    let root = Path::new("/work/shop");
    // In the run's own buffer the root is the run's.
    let run = editor.begin_run(root, root, "make", false);
    editor.show(run);
    for keys in ["C-x p c", "C-c c c"] {
        send(&mut d, &mut editor, keys);
        assert_eq!(
            prompt_label(&editor).as_deref(),
            Some("Run in /work/shop: ")
        );
        send(&mut d, &mut editor, "C-g");
    }
    editor.show(buffer);
    send(&mut d, &mut editor, "C-u C-x p c");
    let label = prompt_label(&editor);
    assert_eq!(label.as_deref(), Some("Run in /work/shop/src: "));
}

#[cfg(unix)]
#[test]
fn an_empty_answer_runs_the_last_command() {
    let (mut d, mut editor) = at("alpha\n", &[0]);
    let buffer = editor.window().buffer();
    editor.set_buffer_directory(buffer, "/w".into());
    let asked = |command: &str| RunRequest::Compile {
        buffer,
        command: command.into(),
        here: false,
        secret: false,
    };
    send(&mut d, &mut editor, "C-x p c RET");
    assert_eq!(editor.take_run_requests(), [], "none yet");
    send(&mut d, &mut editor, "C-x p c m a k e RET");
    assert_eq!(editor.take_run_requests(), [asked("make")]);
    editor.begin_run(Path::new("/w"), Path::new("/w"), "make", false);
    send(&mut d, &mut editor, "C-x p c RET");
    assert_eq!(editor.take_run_requests(), [asked("make")]);
}

#[test]
fn the_keys_of_errors_and_of_a_run_s_buffer_ask_the_host() {
    let (mut d, mut editor) = at("alpha\n", &[0]);
    let buffer = editor.window().buffer();
    let step = |count| RunRequest::Step { buffer, count };
    send(&mut d, &mut editor, "C-x ` C-c c n C-c c p C-u 3 C-x `");
    let asked = editor.take_run_requests();
    assert_eq!(asked, [step(1), step(1), step(-1), step(3)]);
    send(&mut d, &mut editor, "C-c c 1 C-c c r C-c c k C-c c v");
    assert_eq!(
        editor.take_run_requests(),
        [
            RunRequest::First { buffer },
            RunRequest::Again {
                buffer,
                edit: false
            },
            RunRequest::Kill { buffer },
            RunRequest::Show { buffer },
        ]
    );
    let run = editor.begin_run(Path::new("/w"), Path::new("/w"), "make", false);
    editor.show(run);
    send(&mut d, &mut editor, "g C-c C-k");
    assert_eq!(
        editor.take_run_requests(),
        [
            RunRequest::Again {
                buffer: run,
                edit: false
            },
            RunRequest::Kill { buffer: run },
        ]
    );
    send(&mut d, &mut editor, "q");
    assert_eq!(editor.window().buffer(), buffer);
}
