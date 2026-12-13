//! A visit (ADR 0292, step 2): a space away in the frame for one request of its agent, then the
//! front as it was, the space keeping what was done in its tree.
//!
//! Must not depend on: `app` or `dispatch`; these drive an editor alone, with no window.

use oso_core::buffer::Buffer;
use oso_core::frame::Way;

use super::super::Spaces;
use super::super::beside::tests::{layout, two_spaces};
use super::super::tests::{add, editor, shown};

#[test]
fn a_visit_keeps_what_it_did_in_the_space_and_gives_the_front_back_as_it_was() {
    let mut editor = editor();
    let (mut spaces, one, two, _) = two_spaces(&mut editor);
    editor.split_window(Way::Down, false).unwrap();
    let notes = editor.add_buffer(Buffer::from_text("notes.md", "n"));
    let before = (layout(&editor), editor.buffers_by_recency());
    let visit = spaces.visit(&mut editor, two).unwrap();
    assert_eq!(shown(&editor), ["*claude: two*"], "the space's tree");
    editor.split_window(Way::Across, true).unwrap();
    editor.show(notes);
    spaces.end_visit(&mut editor, visit);
    assert_eq!(
        (layout(&editor), editor.buffers_by_recency()),
        before,
        "the front's windows, selection and buffer order"
    );
    assert_eq!(spaces.current(), Some(one), "still in front");
    spaces.enter(&mut editor, two).unwrap();
    assert_eq!(shown(&editor), ["*claude: two*", "notes.md"]);
    assert_eq!(editor.shown(editor.window()).name(), "notes.md");
}

#[test]
fn only_a_space_away_is_visited() {
    let mut editor = editor();
    let (mut spaces, one, two, _) = two_spaces(&mut editor);
    assert!(
        spaces.visit(&mut editor, one).is_err(),
        "the space in front"
    );
    assert!(spaces.visit(&mut editor, 9).is_err(), "no such space");
    let scratch = editor.add_buffer(Buffer::new(oso_core::editor::SCRATCH));
    spaces.turn_off(&mut editor, scratch).unwrap();
    assert!(spaces.visit(&mut editor, two).is_err(), "spaces off");
}

#[test]
fn a_space_never_entered_is_visited_with_its_first_tree_and_keeps_it() {
    let mut editor = editor();
    let mut spaces = Spaces::default();
    let one = add(&mut spaces, "/src/one");
    let two = add(&mut spaces, "/src/two");
    spaces.enter(&mut editor, one).unwrap();
    let session = editor.add_buffer(Buffer::from_text("*claude: two*", "c"));
    spaces.showed(two, Some(session), None);
    let before = layout(&editor);
    let visit = spaces.visit(&mut editor, two).unwrap();
    assert_eq!(shown(&editor), ["*claude: two*"]);
    let notes = editor.add_buffer(Buffer::from_text("notes.md", "n"));
    editor.show(notes);
    spaces.end_visit(&mut editor, visit);
    assert_eq!(layout(&editor), before);
    spaces.enter(&mut editor, two).unwrap();
    assert_eq!(shown(&editor), ["notes.md"], "as the visit left it");
}

#[test]
fn a_prompt_the_visit_opened_is_closed_before_the_front_comes_back() {
    let mut editor = editor();
    let (mut spaces, _, two, _) = two_spaces(&mut editor);
    let before = layout(&editor);
    let visit = spaces.visit(&mut editor, two).unwrap();
    editor.ask("Question?", "save-buffer").unwrap();
    spaces.end_visit(&mut editor, visit);
    assert!(editor.prompt().is_none());
    assert_eq!(layout(&editor), before);
}
