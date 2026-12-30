//! The tests of a session as one window.
//!
//! Must not depend on: a window or the file system.

use super::*;
use crate::buffer::{Buffer, BufferId};
use crate::frame::{FrameSize, Way};

struct Session {
    editor: Editor,
    host: BufferId,
    carrier: WindowId,
    below: WindowId,
    right: WindowId,
}

/// A conversation with a composer and a strip docked in it, a file under it and one at its right.
fn session() -> Session {
    let mut editor = Editor::default();
    editor.set_frame_size(FrameSize {
        rows: 60,
        columns: 160,
    });
    let host = editor.add_native_session_buffer("*claude: s*");
    let right = editor.split_window(Way::Across, false).unwrap();
    let below = editor.split_window(Way::Down, false).unwrap();
    let carrier = editor.window().id();
    editor.show(host);
    for (name, slot, mode) in [
        ("*compose: s*", DockSlot::Composer, Mode::Composer),
        ("*todo: s*", DockSlot::Strip, Mode::Fundamental),
    ] {
        let docked = editor.add_internal_buffer(name, mode);
        editor.set_internal_text(docked, "one");
        editor.set_dock(host, slot, Some(docked));
    }
    Session {
        editor,
        host,
        carrier,
        below,
        right,
    }
}

#[test]
fn windmove_leaves_a_session_as_one_window_from_any_part_of_it() {
    let mut session = session();
    let editor = &mut session.editor;
    let parts = [
        Some(session.carrier),
        editor.dock_window(session.host, DockSlot::Composer),
        editor.dock_window(session.host, DockSlot::Strip),
    ];
    for part in parts {
        for (side, to) in [(Side::Down, session.below), (Side::Right, session.right)] {
            editor.select_window(part.unwrap());
            assert_eq!(Some(editor.window().id()), part);
            assert_eq!(editor.windmove(side), Ok(()));
            assert_eq!(editor.window().id(), to);
        }
        editor.select_window(part.unwrap());
        assert_eq!(editor.windmove(Side::Up), Err(NoWindow(Side::Up)));
        assert_eq!(Some(editor.window().id()), part, "it stays");
    }
}

#[test]
fn the_way_in_is_the_composer_if_it_shows() {
    let mut session = session();
    let editor = &mut session.editor;
    let composer = editor
        .dock_window(session.host, DockSlot::Composer)
        .unwrap();
    for (from, side) in [(session.below, Side::Up), (session.right, Side::Left)] {
        editor.select_window(session.carrier);
        editor.set_dock_hidden(session.host, DockSlot::Composer, false);
        editor.select_window(from);
        editor.windmove(side).unwrap();
        assert_eq!(editor.window().id(), composer);
        editor.set_dock_hidden(session.host, DockSlot::Composer, true);
        editor.select_window(from);
        editor.windmove(side).unwrap();
        assert_eq!(editor.window().id(), session.carrier, "hidden");
    }
}

#[test]
fn switching_to_a_session_comes_into_its_composer_but_not_from_the_session() {
    let mut session = session();
    let editor = &mut session.editor;
    let composer = editor
        .dock_window(session.host, DockSlot::Composer)
        .unwrap();
    editor.select_window(session.carrier);
    editor.switch_to_named("*claude: s*").unwrap();
    assert_eq!(editor.window().id(), session.carrier, "it was there");
    let notes = editor.add_buffer(Buffer::from_text("notes", ""));
    editor.show(notes);
    editor.switch_to_named("*claude: s*").unwrap();
    assert_eq!(editor.window().id(), composer);
}

#[test]
fn closing_the_other_window_comes_into_the_composer_if_it_shows() {
    for hidden in [false, true] {
        let mut session = session();
        let editor = &mut session.editor;
        let composer = editor
            .dock_window(session.host, DockSlot::Composer)
            .unwrap();
        editor.set_dock_hidden(session.host, DockSlot::Composer, hidden);
        let to = if hidden { session.carrier } else { composer };
        // `C-x 0`, from the conversation to the file and back.
        editor.select_window(session.carrier);
        editor.select_window(session.below);
        editor.delete_window().unwrap();
        assert_eq!(editor.window().id(), to, "C-x 0");
        // `q` in a window made for a list, shown from the conversation.
        editor.select_window(session.carrier);
        let list = editor.add_buffer(Buffer::from_text("list", ""));
        let made = editor.split_window(Way::Down, true).unwrap();
        editor.select_window(session.carrier);
        editor.note_display(made, true);
        editor.select_window(made);
        editor.show(list);
        editor.begin_command();
        assert_eq!(editor.quit_window(), Some(list));
        assert!(editor.window_by_id(made).is_none(), "deleted");
        assert_eq!(editor.window().id(), to, "q");
    }
}

#[test]
fn closing_a_window_on_the_same_conversation_or_to_a_file_comes_into_no_composer() {
    let mut session = session();
    let editor = &mut session.editor;
    // The conversation in two windows: the one selected goes, and point stays in the conversation.
    editor.select_window(session.below);
    editor.show(session.host);
    editor.select_window(session.carrier);
    editor.select_window(session.below);
    editor.delete_window().unwrap();
    assert_eq!(editor.window().id(), session.carrier);
    // The session goes: the file is what is left.
    editor.select_window(session.right);
    editor.select_window(session.carrier);
    editor.delete_window().unwrap();
    assert_eq!(editor.window().id(), session.right);
}

#[test]
fn a_composer_that_sends_nothing_is_come_into_by_no_way_and_can_be_selected() {
    let mut session = session();
    let editor = &mut session.editor;
    let composer = editor
        .dock_window(session.host, DockSlot::Composer)
        .unwrap();
    editor.set_composer_idle(session.host, true);
    editor.select_window(session.below);
    editor.windmove(Side::Up).unwrap();
    assert_eq!(editor.window().id(), session.carrier);
    editor.select_window(session.below);
    editor.other_window(-1);
    assert_eq!(editor.window().id(), session.carrier);
    editor.select_window(composer);
    assert_eq!(editor.window().id(), composer);
    // It sends again.
    editor.set_composer_idle(session.host, false);
    editor.select_window(session.below);
    editor.windmove(Side::Up).unwrap();
    assert_eq!(editor.window().id(), composer);
}
