//! Tests of a header's right group: a language server that starts, a device not selected, a run that writes nothing, and the
//! tests at each save.
//!
//! Must not depend on: the window or the renderer; a status's layout is read.

use oso_core::buffer::Buffer;
use oso_core::editor::{Editor, RunState, ServerFace, Status};
use oso_core::frame::{FrameSize, Way};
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

/// Beside the selected text a device says `still`, without its time, and nothing while it is live
/// (ADR 0314, as amended). Its own window, selected, says all of it.
#[test]
fn a_device_not_selected_says_only_that_its_picture_is_a_still() {
    let mut editor = Editor::with_buffer(Buffer::from_text("main.txt", "text\n"));
    editor.set_frame_size(FrameSize {
        rows: 10,
        columns: 120,
    });
    let device = editor.add_device("*device: iPhone 17*", "iPhone 17");
    let first = editor.window().id();
    editor.split_window(Way::Across, false).unwrap();
    let beside = editor.frame().windows()[1].0;
    editor.select_window(beside);
    editor.show(device);
    let laid = |editor: &mut Editor, note: &str, window, columns| {
        editor.set_mode_note(device, note.to_owned());
        editor.select_window(window);
        let mut status = Status::default();
        editor.drawn_status_into(beside, &mut status);
        let laid = header(&status, (None, false, None), (columns, None, None));
        laid.spans.iter().map(|span| span.text).collect::<String>()
    };
    let still = laid(&mut editor, "still 14:26:05", first, 40);
    assert!(still.ends_with("  still "), "{still:?}");
    assert!(!still.contains("14:26"), "{still:?}");
    for note in ["live", "booting", "off", "failed", "gone"] {
        let quiet = laid(&mut editor, note, first, 40);
        assert!(!quiet.contains(note), "{quiet:?}");
    }
    let selected = laid(&mut editor, "still 14:26:05", beside, 60);
    assert!(selected.ends_with(" still 14:26:05 "), "{selected:?}");
    // The device's name has the room before it, and the word is never cut.
    for columns in 10..40 {
        let narrow = laid(&mut editor, "still 14:26:05", first, columns);
        let whole = narrow.contains("still") && narrow.contains("iPhone 17");
        assert!(whole || !narrow.contains(" s"), "{narrow:?}");
    }
}

/// A person who does not see it would not know that a save runs code (ADR 0361): the file's name is cut before it.
#[test]
fn that_a_save_runs_tests_stays_in_a_narrow_row() {
    for columns in [30, 24, 20] {
        let mut editor = Editor::with_buffer(Buffer::from_text("station_timetable.rs", "x\n"));
        editor.set_frame_size(FrameSize { rows: 10, columns });
        let here = editor.window().buffer();
        let root = std::path::Path::new("/w/a");
        editor.set_buffer_directory(here, root.to_path_buf());
        editor.set_tests_on_save(root, true);
        let run = editor.begin_run(root, root, "make", false);
        editor.set_run_state(
            run,
            Some(RunState::Goes {
                seconds: 42,
                quiet: 0,
            }),
        );
        let mut status = Status::default();
        editor.drawn_status_into(editor.window().id(), &mut status);
        let laid = header(&status, (None, false, None), (columns, None, None));
        let said: String = laid.spans.iter().map(|span| span.text).collect();
        assert!(
            said.contains("tests on save") && said.contains('…'),
            "{columns}: {said:?}"
        );
        assert!(!said.contains("run 0:42"), "{columns}: {said:?}");
    }
}

/// That a run writes nothing is faint beside its time, and goes from a narrow row before it (ADR 0361, step 2e).
#[test]
fn that_a_run_writes_nothing_is_faint_and_goes_before_its_time() {
    let mut editor = Editor::with_buffer(Buffer::from_text("main.txt", "x\n"));
    editor.set_frame_size(FrameSize {
        rows: 10,
        columns: 80,
    });
    let root = std::path::Path::new("/w/a");
    let run = editor.begin_run(root, root, "make", false);
    let silent = RunState::Goes {
        seconds: 762,
        quiet: 5,
    };
    editor.set_run_state(run, Some(silent));
    let mut status = Status::default();
    editor.drawn_status_into(editor.window().id(), &mut status);
    let face_of = |text: &str, columns| {
        let laid = header(&status, (None, false, None), (columns, None, None));
        (laid.spans.iter().find(|span| span.text == text)).map(|span| span.face)
    };
    let (time, quiet) = ("run 12:42", ", no output for 5 min");
    assert_eq!(face_of(time, 80), Some(Face::SessionWorking));
    assert_eq!(face_of(quiet, 80), Some(Face::HeaderFaint));
    assert_eq!(face_of(time, 40), Some(Face::SessionWorking));
    assert_eq!(face_of(quiet, 40), None);
}
