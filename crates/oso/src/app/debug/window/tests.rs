//! Where the window of a program's calls opens.
//!
//! Must not depend on: the app or a debugger.

use oso_core::frame::FrameSize;

use super::*;

/// An editor on a file, `columns` wide, and the window's buffer.
fn on_code(columns: usize) -> (Editor, BufferId) {
    let mut editor = Editor::with_buffer(Buffer::visiting("/w/a.rs".into()));
    editor.set_frame_size(FrameSize { rows: 40, columns });
    let buffer = editor.add_debug_window(Path::new("/w"));
    (editor, buffer)
}

fn shown(editor: &Editor) -> usize {
    editor.frame().windows().len()
}

#[test]
fn a_lone_window_is_split_and_the_selection_stays_in_the_code() {
    for columns in [ACROSS, ACROSS - 1] {
        let (mut editor, buffer) = on_code(columns);
        let here = editor.window().id();
        assert!(open(&mut editor, buffer, false));
        assert_eq!((editor.window().id(), shown(&editor)), (here, 2));
        let other = showing(&editor, buffer)[0];
        let row = |id| editor.frame().regions(id).unwrap().area().row;
        assert_eq!(row(other) == row(here), columns == ACROSS);
        // Again it is there already.
        assert!(open(&mut editor, buffer, true));
        assert_eq!(shown(&editor), 2);
    }
}

#[test]
fn a_run_s_window_is_taken_before_another() {
    let (mut editor, buffer) = on_code(120);
    let notes = editor.add_buffer(Buffer::from_text("notes", ""));
    let output = editor.add_debug_output(Path::new("/w"));
    for of in [output, notes] {
        let window = editor.split_window(Way::Across, false).unwrap();
        editor.show_in(window, of);
    }
    let taken = showing(&editor, output);
    assert!(open(&mut editor, buffer, false));
    assert_eq!(showing(&editor, buffer), taken);
    assert_eq!(shown(&editor), 3);
}

#[test]
fn a_session_keeps_its_window_and_one_is_made_below_the_code_only_if_asked() {
    let (mut editor, buffer) = on_code(120);
    let session = editor.add_native_session_buffer("*claude: s*");
    let window = editor.split_window(Way::Across, false).unwrap();
    editor.show_in(window, session);
    let here = editor.window().id();
    assert!(!open(&mut editor, buffer, false));
    assert_eq!(shown(&editor), 2);
    assert!(open(&mut editor, buffer, true));
    assert_eq!((editor.window().id(), shown(&editor)), (here, 3));
    assert_eq!(showing(&editor, session), [window]);
    // In the window's place, a call's file goes in the code's, never in the session's.
    editor.select_window(showing(&editor, buffer)[0]);
    assert_eq!(code_window(&mut editor), Some(here));
}
