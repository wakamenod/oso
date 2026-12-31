//! A file the agent's `open` brings for a space away (ADR 0292): shown in that space's tree
//! during a visit, beside its session, its window selected there, the front left as it was.
//!
//! Must not depend on: `app` or `dispatch`; these drive an editor alone, with no window.

use oso_core::buffer::Buffer;
use oso_core::frame::Way;

use oso_core::editor::Editor;
use oso_core::window::WindowId;

use super::super::Spaces;
use super::super::tests::{add, editor, shown};
use super::{show_beside_session, shows, stand_at_session};

/// Two spaces, `one` in front with the editor's file, and `two` away, entered once with its
/// session alone in one window. Returns the spaces, `one`, `two` and `two`'s session.
pub(in crate::sessions::spaces) fn two_spaces(
    editor: &mut Editor,
) -> (Spaces, usize, usize, oso_core::buffer::BufferId) {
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

/// Each window's name, buffer and primary cursor, in the tree's order, and the one selected.
pub(in crate::sessions::spaces) fn layout(
    editor: &Editor,
) -> (Vec<(WindowId, String, usize)>, WindowId) {
    let windows = (editor.frame().windows().iter())
        .map(|(id, _)| {
            let window = editor.window_by_id(*id).unwrap();
            let name = editor.shown(window).name().to_owned();
            (*id, name, window.selections.primary().cursor)
        })
        .collect();
    (windows, editor.window().id())
}

#[test]
fn a_file_shown_for_a_space_away_goes_beside_its_session_and_the_front_stays() {
    let mut editor = editor();
    let (mut spaces, _, two, session) = two_spaces(&mut editor);
    editor.split_window(Way::Down, false).unwrap();
    let before = layout(&editor);
    let png = editor.add_buffer(Buffer::from_text("shot.png", "png"));
    let visit = spaces.visit(&mut editor, two).unwrap();
    let window = show_beside_session(&mut editor, png, Some(session), |id| id == session);
    assert_eq!(
        shown(&editor),
        ["*claude: two*", "shot.png"],
        "split beside it"
    );
    assert_eq!(editor.window().id(), window, "the file's window selected");
    spaces.end_visit(&mut editor, visit);
    assert_eq!(layout(&editor), before, "the front as it was");
    // Entering the space shows it as the visit left it.
    spaces.enter(&mut editor, two).unwrap();
    assert_eq!(shown(&editor), ["*claude: two*", "shot.png"]);
    assert_eq!(editor.window().id(), window);
}

#[test]
fn a_window_free_of_a_session_takes_the_file_with_no_split() {
    let mut editor = editor();
    let (mut spaces, one, two, session) = two_spaces(&mut editor);
    spaces.enter(&mut editor, two).unwrap();
    let other = editor.split_window(Way::Across, false).unwrap();
    let notes = editor.add_buffer(Buffer::from_text("notes.md", "n"));
    editor.show_in(other, notes);
    spaces.enter(&mut editor, one).unwrap();
    let png = editor.add_buffer(Buffer::from_text("shot.png", "png"));
    let visit = spaces.visit(&mut editor, two).unwrap();
    assert_eq!(
        show_beside_session(&mut editor, png, Some(session), |id| id == session),
        other
    );
    assert_eq!(shown(&editor), ["*claude: two*", "shot.png"]);
    spaces.end_visit(&mut editor, visit);
}

#[test]
fn a_file_shown_already_keeps_its_window() {
    let mut editor = editor();
    let (mut spaces, _, two, session) = two_spaces(&mut editor);
    let png = editor.add_buffer(Buffer::from_text("shot.png", "png"));
    let visit = spaces.visit(&mut editor, two).unwrap();
    let first = show_beside_session(&mut editor, png, Some(session), |id| id == session);
    let again = show_beside_session(&mut editor, png, Some(session), |id| id == session);
    assert_eq!(first, again);
    assert_eq!(
        shown(&editor),
        ["*claude: two*", "shot.png"],
        "no second split"
    );
    spaces.end_visit(&mut editor, visit);
}

#[test]
fn a_tree_without_the_session_a_switch_shows_gets_it_first_and_the_file_beside_it() {
    let mut editor = editor();
    let (mut spaces, one, two, session) = two_spaces(&mut editor);
    // The space's one window shows a file, not its session.
    spaces.enter(&mut editor, two).unwrap();
    let readme = editor.add_buffer(Buffer::from_text("README.md", "r"));
    editor.show(readme);
    spaces.enter(&mut editor, one).unwrap();
    let png = editor.add_buffer(Buffer::from_text("shot.png", "png"));
    let visit = spaces.visit(&mut editor, two).unwrap();
    show_beside_session(&mut editor, png, Some(session), |id| id == session);
    assert_eq!(shown(&editor), ["*claude: two*", "shot.png"]);
    spaces.end_visit(&mut editor, visit);
}

/// What is shown beside a session goes by the window it stands in, which a visit may find elsewhere.
#[test]
fn a_visit_stands_at_the_session_or_at_the_one_a_switch_shows() {
    let mut editor = editor();
    let (mut spaces, _, two, lead) = two_spaces(&mut editor);
    let worker = editor.add_buffer(Buffer::from_text("*claude: worker*", "w"));
    let visit = spaces.visit(&mut editor, two).unwrap();
    let first = editor.window().id();
    // The worker has no window there: the one a switch shows is stood at.
    let other = editor.split_window(Way::Across, true).unwrap();
    let file = editor.add_buffer(Buffer::from_text("notes.md", "n"));
    editor.show_in(other, file);
    editor.select_window(other);
    stand_at_session(&mut editor, Some(worker), Some(lead));
    assert_eq!(editor.window().id(), first);
    assert!(shows(&editor, lead) && shows(&editor, file) && !shows(&editor, worker));
    // It has one now.
    editor.show_in(other, worker);
    stand_at_session(&mut editor, Some(worker), Some(lead));
    assert_eq!(editor.window().id(), other);
    // Neither shows: the selected window gets the one a switch would show there.
    editor.show_in(first, file);
    editor.show_in(other, file);
    stand_at_session(&mut editor, Some(worker), Some(lead));
    assert_eq!(editor.window().buffer(), lead);
    spaces.end_visit(&mut editor, visit);
    assert!(!shows(&editor, lead), "the front is as it was");
}
