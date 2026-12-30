//! `C-x o` over sessions' windows and what is docked in them (ADR 0308), and the window the
//! `-other-window` commands act on.
//!
//! Must not depend on: the host's window.

use crate::buffer::{Buffer, BufferId, Mode};
use crate::editor::Editor;
use crate::frame::{FrameSize, Way};
use crate::window::{DockSlot, WindowId};

/// An editor with a session's conversation in its only window, a composer, a strip and a card docked in
/// it: the conversation's window and these, in that order.
fn session() -> (Editor, BufferId, [WindowId; 4]) {
    let mut editor = Editor::with_buffer(Buffer::from_text("a", "one\ntwo\n"));
    editor.set_frame_size(FrameSize {
        rows: 60,
        columns: 160,
    });
    let host = editor.add_native_session_buffer("*claude: s*");
    editor.show(host);
    let conversation = editor.window().id();
    let mut docks = [
        (DockSlot::Composer, Mode::Composer),
        (DockSlot::Strip, Mode::Fundamental),
        (DockSlot::Request, Mode::Request),
    ]
    .map(|(slot, mode)| {
        let mut buffer = Buffer::from_text("docked", "x");
        buffer.set_mode(mode);
        let buffer = editor.add_buffer(buffer);
        editor.set_dock(host, slot, Some(buffer));
        editor.dock_window(host, slot).unwrap()
    })
    .into_iter();
    let mut next = || docks.next().unwrap();
    let windows = [conversation, next(), next(), next()];
    (editor, host, windows)
}

fn selected(editor: &Editor) -> WindowId {
    editor.window().id()
}

/// `C-x o`, `count` times on: the window it selects.
fn on(editor: &mut Editor, count: isize) -> WindowId {
    editor.other_window(count);
    selected(editor)
}

#[test]
fn alone_a_session_is_gone_through_side_by_side() {
    let (mut editor, host, [conversation, composer, strip, card]) = session();
    for next in [strip, card, composer, conversation] {
        assert_eq!(on(&mut editor, 1), next);
    }
    assert_eq!(on(&mut editor, -1), composer);
    editor.set_dock(host, DockSlot::Request, None);
    editor.set_dock(host, DockSlot::Strip, None);
    // The two sides.
    for next in [conversation, composer, conversation] {
        assert_eq!(on(&mut editor, 1), next);
    }
    // One hidden is not gone to.
    editor.set_dock_hidden(host, DockSlot::Composer, true);
    assert_eq!(on(&mut editor, 1), conversation);
    assert_eq!(editor.next_window(), None);
}

/// Whatever part of it was used last, `C-x o` comes to the composer while it shows, else to the
/// conversation, as `windmove` does.
#[test]
fn beside_another_window_a_session_is_one_stop_come_into_at_its_composer() {
    let (mut editor, host, [conversation, composer, strip, card], file) = beside_a_file();
    for (hidden, to) in [(false, composer), (true, conversation)] {
        editor.set_dock_hidden(host, DockSlot::Composer, hidden);
        for part in [conversation, strip, card, to] {
            for count in [1, -1, 3] {
                editor.select_window(part);
                assert_eq!(on(&mut editor, count), file);
                assert_eq!(on(&mut editor, count), to, "{hidden}, by {count}");
            }
            // All the way around, it stays where it is.
            editor.select_window(part);
            assert_eq!(on(&mut editor, 2), part);
        }
    }
}

#[test]
fn of_two_sessions_each_is_come_into_by_what_it_shows() {
    let (mut editor, _, [first, composer, ..]) = session();
    let second = editor.split_window(Way::Across, false).unwrap();
    let host = editor.add_native_session_buffer("*claude: t*");
    editor.show_in(second, host);
    let mut draft = Buffer::from_text("*compose: t*", "");
    draft.set_mode(Mode::Composer);
    let draft = editor.add_buffer(draft);
    editor.set_dock(host, DockSlot::Composer, Some(draft));
    let its = editor.dock_window(host, DockSlot::Composer).unwrap();
    editor.select_window(first);
    assert_eq!(on(&mut editor, 1), its);
    assert_eq!(on(&mut editor, 1), composer);
    editor.set_dock_hidden(host, DockSlot::Composer, true);
    assert_eq!(on(&mut editor, 1), second);
    assert_eq!(on(&mut editor, 1), composer);
}

/// From the side window, `C-x o` goes to the session at its composer; the other window of either is the
/// conversation (ADR 0121, ADR 0190).
#[test]
fn from_the_side_window_a_session_is_come_into_at_its_composer() {
    let (mut editor, host, [conversation, composer, ..]) = session();
    let list = editor.add_internal_buffer("*Spaces*", Mode::Sessions);
    let side = editor.show_side_window(list, 32);
    for (hidden, to) in [(false, composer), (true, conversation)] {
        editor.set_dock_hidden(host, DockSlot::Composer, hidden);
        editor.select_window(side);
        assert_eq!(selected(&editor), side);
        assert_eq!(editor.next_window(), Some(conversation));
        assert_eq!(on(&mut editor, 1), to);
    }
}

#[test]
fn the_other_window_of_a_session_is_its_conversation() {
    let (mut editor, _, [conversation, composer, strip, card]) = session();
    for dock in [composer, strip, card] {
        editor.select_window(dock);
        assert_eq!(editor.next_window(), Some(conversation));
    }
    let file = editor.split_window(Way::Across, false).unwrap();
    for dock in [composer, strip, card] {
        editor.select_window(dock);
        assert_eq!(editor.next_window(), Some(conversation));
    }
    // From the composer to a file, the file's is the conversation.
    editor.select_window(composer);
    editor.select_window(file);
    assert_eq!(editor.next_window(), Some(conversation));
    editor.select_window(conversation);
    assert_eq!(editor.next_window(), Some(file));
}

/// The session of [`session`] with a file beside it, and that window.
fn beside_a_file() -> (Editor, BufferId, [WindowId; 4], WindowId) {
    let (mut editor, host, windows) = session();
    let file = editor.split_window(Way::Across, false).unwrap();
    let notes = editor.add_buffer(Buffer::from_text("notes", "n\n"));
    editor.show_in(file, notes);
    (editor, host, windows, file)
}

/// A session in two windows is two stops: its docks go to the one selected last, and `C-x o` comes to
/// the conversation in each.
#[test]
fn a_session_in_two_windows_is_two_stops() {
    let (mut editor, _, [first, composer, ..]) = session();
    let second = editor.split_window(Way::Across, false).unwrap();
    editor.select_window(composer);
    for stop in [second, first, second] {
        assert_eq!(on(&mut editor, 1), stop);
        assert_eq!(editor.dock_host(composer), Some(stop), "its docks with it");
    }
}

/// `C-x 0` from a composer goes to another window, never to the composer that went with the
/// conversation.
#[test]
fn c_x_0_from_a_composer_goes_to_a_window_that_shows() {
    let (mut editor, _, [_, composer, ..], file) = beside_a_file();
    editor.select_window(file);
    editor.select_window(composer);
    editor.delete_window().unwrap();
    assert_eq!(selected(&editor), file);
    assert!(editor.regions(composer).is_none());
    assert_eq!(on(&mut editor, 1), file);
}

#[test]
fn c_x_1_from_a_composer_keeps_the_conversation_and_its_docks() {
    let (mut editor, _, [conversation, composer, ..], _) = beside_a_file();
    editor.select_window(composer);
    assert!(editor.delete_other_windows());
    assert_eq!(selected(&editor), conversation);
    assert!(editor.regions(composer).is_some());
    assert_eq!(on(&mut editor, -1), composer);
}
