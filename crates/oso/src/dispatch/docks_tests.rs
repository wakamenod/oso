//! A window docked under a session's transcript (ADR 0170), as the agent channel reaches it:
//! an agent's move into one is undone, and its changes there are refused.
//!
//! Must not depend on: `app` or winit; an editor with a composer docked.

use oso_core::buffer::{Buffer, Mode};
use oso_core::command::Reach;
use oso_core::editor::Editor;
use oso_core::frame::{FrameSize, Way};
use oso_core::key::KeySequence;
use oso_core::window::DockSlot;

use super::Dispatcher;
use super::args::Given;

fn docked() -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_text("*claude: s*", "one\n"));
    editor.set_frame_size(FrameSize {
        rows: 30,
        columns: 80,
    });
    let host = editor.window().buffer();
    let mut input = Buffer::from_text("*compose: s*", "");
    input.set_mode(Mode::Composer);
    let input = editor.add_buffer(input);
    editor.set_dock(host, DockSlot::Composer, Some(input));
    editor
}

/// `C-x o` comes into a session's composer while it shows (ADR 0308): an agent's does not leave point
/// there, as keys meant for the file would be typed in it.
#[test]
fn an_agents_move_to_a_session_whose_composer_shows_is_undone() {
    let mut editor = docked();
    let host = editor.window().buffer();
    let composer = editor.dock_window(host, DockSlot::Composer).unwrap();
    let file = editor.split_window(Way::Across, false).unwrap();
    let notes = editor.add_buffer(Buffer::from_text("notes", ""));
    editor.show_in(file, notes);
    editor.select_window(composer);
    editor.select_window(file);
    let mut d = Dispatcher::new();
    let ran = d.run_for_agent(&mut editor, "other-window", Given::Nothing, Reach::Look);
    assert!(ran.is_ok());
    assert_eq!(editor.window().id(), file, "back where the person was");
    d.handle_keys(&mut editor, "C-x o".parse::<KeySequence>().unwrap().0);
    assert_eq!(
        editor.window().id(),
        composer,
        "the person's own goes there"
    );
}

#[test]
fn an_agents_move_into_a_dock_is_undone_and_its_change_there_refused() {
    let mut editor = docked();
    let host = editor.window().buffer();
    let transcript = editor.window().id();
    let mut d = Dispatcher::new();
    let ran = d.run_for_agent(&mut editor, "other-window", Given::Nothing, Reach::Look);
    assert!(ran.is_ok());
    assert_eq!(
        editor.window().id(),
        transcript,
        "back where the person was"
    );
    // The person went into the composer: the agent may not write there.
    let composer = editor.dock_window(host, DockSlot::Composer).unwrap();
    editor.select_window(composer);
    let refused = d.run_for_agent(&mut editor, "insert", Given::Text("hi"), Reach::Change);
    assert!(refused.is_err());
    assert!(editor.current().1.text().is_empty());
}
