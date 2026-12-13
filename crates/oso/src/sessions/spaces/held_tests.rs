//! A file the agent's `open` brought for a space away (ADR 0292): the frame's tree is left as it
//! was, and the space shows the file beside its session once it is in front.
//!
//! Must not depend on: `app` or `dispatch`; these drive an editor alone, with no window.

use oso_core::buffer::{Buffer, BufferId};
use oso_core::editor::Editor;
use oso_core::frame::Way;
use oso_core::window::WindowId;

use super::super::Spaces;
use super::super::tests::{add, editor, shown};

/// Each window's name, buffer and primary cursor, in the tree's order, and the one selected.
fn layout(editor: &Editor) -> (Vec<(WindowId, String, usize)>, WindowId) {
    let windows = (editor.frame().windows().iter())
        .map(|(id, _)| {
            let window = editor.window_by_id(*id).unwrap();
            let name = editor.shown(window).name().to_owned();
            (*id, name, window.selections.primary().cursor)
        })
        .collect();
    (windows, editor.window().id())
}

/// Two spaces, `one` in front with the editor's file, and `two` away, entered once with its
/// session alone in one window. Returns the spaces, `one`, `two` and `two`'s session.
fn two_spaces(editor: &mut Editor) -> (Spaces, usize, usize, BufferId) {
    let mut spaces = Spaces::default();
    let one = add(&mut spaces, "/src/one");
    let two = add(&mut spaces, "/src/two");
    spaces.enter(editor, one).unwrap();
    let session = editor.add_buffer(Buffer::from_text("*claude: two*", "c"));
    spaces.showed(two, Some(session), None);
    spaces.enter(editor, two).unwrap();
    assert_eq!(shown(editor), ["*claude: two*"]);
    spaces.enter(editor, one).unwrap();
    (spaces, one, two, session)
}

#[test]
fn a_file_held_for_a_space_away_leaves_the_front_as_it_was() {
    let mut editor = editor();
    let (mut spaces, _, two, session) = two_spaces(&mut editor);
    editor.split_window(Way::Down, false).unwrap();
    let before = layout(&editor);
    let png = editor.add_buffer(Buffer::from_text("shot.png", "png"));
    spaces.hold_file(two, png, None);
    let is_session = |id: BufferId| id == session;
    assert_eq!(
        spaces.show_held(&mut editor, is_session),
        None,
        "not in front"
    );
    assert_eq!(layout(&editor), before, "no window, buffer or cursor moved");
}

#[test]
fn entering_the_space_shows_the_file_beside_its_session_which_stays_selected() {
    let mut editor = editor();
    let (mut spaces, one, two, session) = two_spaces(&mut editor);
    let first = editor.add_buffer(Buffer::from_text("first.png", "1"));
    let last = editor.add_buffer(Buffer::from_text("last.png", "2"));
    spaces.hold_file(two, first, None);
    spaces.hold_file(two, last, Some(3));
    spaces.enter(&mut editor, two).unwrap();
    let shown_held = spaces.show_held(&mut editor, |id| id == session).unwrap();
    assert_eq!(shown_held.buffer, last, "the file held last");
    assert_eq!(shown_held.line, Some(3));
    assert_eq!(
        shown(&editor),
        ["*claude: two*", "last.png"],
        "split beside it"
    );
    assert_eq!(editor.shown(editor.window()).name(), "*claude: two*");
    assert_eq!(
        editor.window_by_id(shown_held.window).unwrap().buffer(),
        last
    );
    assert_eq!(
        spaces.show_held(&mut editor, |id| id == session),
        None,
        "shown once"
    );
    // Space one's tree came back as it was.
    spaces.enter(&mut editor, one).unwrap();
    assert_eq!(shown(&editor), ["a.rs"]);
}

#[test]
fn a_window_free_of_a_session_takes_the_file_with_no_split() {
    let mut editor = editor();
    let (mut spaces, _, two, session) = two_spaces(&mut editor);
    spaces.enter(&mut editor, two).unwrap();
    let other = editor.split_window(Way::Across, false).unwrap();
    let notes = editor.add_buffer(Buffer::from_text("notes.md", "n"));
    editor.show_in(other, notes);
    let png = editor.add_buffer(Buffer::from_text("shot.png", "png"));
    spaces.hold_file(two, png, None);
    let shown_held = spaces.show_held(&mut editor, |id| id == session).unwrap();
    assert_eq!(shown_held.window, other);
    assert_eq!(shown(&editor), ["*claude: two*", "shot.png"]);
    assert_eq!(editor.shown(editor.window()).name(), "*claude: two*");
}

#[test]
fn a_space_never_entered_shows_the_file_beside_its_last_session() {
    let mut editor = editor();
    let mut spaces = Spaces::default();
    let one = add(&mut spaces, "/src/one");
    let two = add(&mut spaces, "/src/two");
    spaces.enter(&mut editor, one).unwrap();
    let session = editor.add_buffer(Buffer::from_text("*claude: two*", "c"));
    spaces.showed(two, Some(session), None);
    let png = editor.add_buffer(Buffer::from_text("shot.png", "png"));
    spaces.hold_file(two, png, None);
    spaces.enter(&mut editor, two).unwrap();
    let shown_held = spaces.show_held(&mut editor, |id| id == session).unwrap();
    assert_eq!(shown(&editor), ["shot.png", "*claude: two*"]);
    assert_eq!(
        editor.window_by_id(shown_held.window).unwrap().buffer(),
        png
    );
}

#[test]
fn a_file_killed_while_held_shows_nothing() {
    let mut editor = editor();
    let (mut spaces, _, two, session) = two_spaces(&mut editor);
    let png = editor.add_buffer(Buffer::from_text("shot.png", "png"));
    spaces.hold_file(two, png, None);
    editor.kill_buffer(png);
    spaces.enter(&mut editor, two).unwrap();
    assert_eq!(spaces.show_held(&mut editor, |id| id == session), None);
    assert_eq!(shown(&editor), ["*claude: two*"]);
}
