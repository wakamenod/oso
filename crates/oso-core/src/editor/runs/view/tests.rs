//! Tests of the view of the tests that failed in a run, and of the window that follows it (ADR 0361).
//!
//! Must not depend on: the host's threads, files or processes.

use std::path::Path;

use super::*;
use crate::buffer::Buffer;
use crate::editor::RunState;
use crate::frame::FrameSize;
use crate::window::Window;

fn failures(editor: &mut Editor, run: BufferId, names: &[&str]) -> BufferId {
    let mut view = RunView::default();
    for (at, name) in names.iter().enumerate() {
        view.failures.push(RunFailure {
            start: view.text.len(),
            place: Some(at),
            line: (*name).into(),
        });
        view.text.push_str(name);
        view.text.push_str("\nwhy\n");
    }
    editor.write_run_view(run, view).unwrap()
}

fn begun(editor: &mut Editor) -> BufferId {
    let root = Path::new("/work/shop");
    editor.begin_run(root, root, "cargo test", false)
}

/// Code in the selected window, and the output of a run in another, which it gives.
fn split() -> (Editor, BufferId, WindowId) {
    let mut editor = Editor::default();
    editor.set_frame_size(FrameSize {
        rows: 40,
        columns: 80,
    });
    let code = editor.add_buffer(Buffer::from_text("code", &"line\n".repeat(200)));
    editor.show(code);
    let run = begun(&mut editor);
    let window = editor.display_buffer(run, |_, _| false, false).unwrap();
    (editor, run, window)
}

fn shown(editor: &Editor, window: WindowId) -> Option<BufferId> {
    editor.window_by_id(window).map(Window::buffer)
}

#[test]
fn a_view_is_withheld_belongs_to_its_run_and_goes_as_the_next_begins() {
    let mut editor = Editor::default();
    let run = begun(&mut editor);
    assert_eq!(editor.run_view(run), None);
    let view = failures(&mut editor, run, &["a", "b"]);
    let buffer = editor.buffer(view).unwrap();
    assert_eq!(
        (buffer.name(), buffer.mode()),
        ("*tests: shop*", Mode::Tests)
    );
    assert!(buffer.withheld_from_agents());
    assert_eq!(editor.run_view(run), Some(view));
    assert_eq!(editor.run_output(view), Some(run));
    assert_eq!(editor.run_root(view), Path::new("/work/shop"));
    assert_eq!(editor.run_for(view), Some(run));
    let at = |offset| editor.run_failure_at(view, offset);
    assert_eq!(
        [at(0), at(5), at(6), at(100)],
        [Some(0), Some(0), Some(1), Some(1)]
    );

    assert_eq!(begun(&mut editor), run);
    assert_eq!(
        (editor.run_view(run), editor.run_failure_at(view, 0)),
        (None, None)
    );
    assert_eq!(
        editor.run_output(view),
        Some(run),
        "its window still knows its run"
    );
    assert_eq!(
        failures(&mut editor, run, &["c"]),
        view,
        "the buffer is used again"
    );
}

#[test]
fn the_view_takes_the_output_s_window_and_q_closes_it_as_it_would_have() {
    let (mut editor, run, window) = split();
    let code = editor.window().id();
    let view = failures(&mut editor, run, &["a"]);
    assert!(editor.swap_run_buffer(window, view));
    assert_eq!(shown(&editor, window), Some(view));
    assert!(editor.swap_run_buffer(window, run));
    assert!(editor.swap_run_buffer(window, view));
    assert!(!editor.swap_run_buffer(code, view), "it shows neither");
    editor.select_window(window);
    assert_eq!(editor.quit_window(), Some(view));
    assert_eq!(shown(&editor, window), None);
    assert_eq!(editor.window().id(), code);
}

#[test]
fn q_puts_the_code_that_followed_back_unless_the_person_went_there() {
    for went in [false, true] {
        let (mut editor, run, window) = split();
        let code = editor.window().id();
        let before = shown(&editor, code).unwrap();
        editor.put_in_window(code, 500);
        let view = failures(&mut editor, run, &["a"]);
        editor.swap_run_buffer(window, view);
        editor.select_window(window);
        let other = editor.add_buffer(Buffer::from_text("other", "x\ny\n"));
        for _ in 0..2 {
            editor.leave_run_window();
            assert_eq!(editor.window().id(), code);
            editor.note_followed(window);
            editor.show(other);
            editor.select_window(window);
        }
        if went {
            editor.select_window(code);
            editor.keep_followed_if_there();
            editor.select_window(window);
        }
        editor.quit_window();
        let now = editor.window_by_id(code).unwrap();
        if went {
            assert_eq!(now.buffer(), other);
        } else {
            assert_eq!(now.buffer(), before);
            assert_eq!(now.selections.primary().cursor, 500);
        }
    }
}

#[test]
fn a_header_says_how_many_tests_failed_until_the_view_or_the_output_shows() {
    let (mut editor, run, window) = split();
    let view = failures(&mut editor, run, &["a"]);
    let state = Some(RunState::TestsFailed { failed: 1 });
    let here = editor.window().buffer();
    editor.show_in(window, here);
    editor.set_run_state(run, state);
    editor.note_runs_seen();
    assert_eq!(editor.run_state_for(run), state);
    editor.show_in(window, view);
    editor.note_runs_seen();
    assert_eq!(editor.run_state_for(run), None);
}
