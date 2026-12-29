//! Spaces on and off (ADR 0194): each side gives back its tree exactly, with the trees kept
//! behind it, and nothing enters or adopts a space while spaces are off.
//!
//! Must not depend on: `app` or `dispatch`; these drive an editor alone, with no window.

use oso_core::buffer::{Buffer, BufferId};
use oso_core::editor::{Editor, SCRATCH};
use oso_core::frame::Way;
use oso_core::selection::SelectionSet;
use oso_core::window::WindowId;

use super::super::beside::show_beside_session;
use super::super::beside::tests::two_spaces;
use super::super::tests::{add, editor, shown};
use super::super::{Refused, Spaces, Zoom};

fn ids(editor: &Editor) -> Vec<WindowId> {
    editor.frame().windows().iter().map(|(id, _)| *id).collect()
}

fn scratch(editor: &mut Editor) -> BufferId {
    editor.add_buffer(Buffer::new(SCRATCH))
}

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

#[test]
fn on_off_on_gives_back_the_spaces_tree_as_it_was_left() {
    let mut editor = editor();
    let scratch = scratch(&mut editor);
    let mut spaces = Spaces::default();
    let one = add(&mut spaces, "/src/one");
    spaces.adopt(one);
    editor.split_window(Way::Across, false).unwrap();
    editor.current_mut().0.selections = SelectionSet::new(700);
    editor.follow_cursor();
    editor.other_window(1);
    editor.current_mut().0.selections = SelectionSet::new(30);
    let before = layout(&editor);

    spaces.turn_off(&mut editor, scratch).unwrap();
    assert!(spaces.is_off());
    assert_eq!(
        shown(&editor),
        [SCRATCH],
        "the plain side starts with *scratch* alone"
    );
    assert_eq!(spaces.current(), None, "no space is in front while off");

    spaces.turn_on(&mut editor, scratch).unwrap();
    assert!(!spaces.is_off());
    assert_eq!(layout(&editor), before);
    assert_eq!(spaces.current(), Some(one));
}

#[test]
fn off_on_off_gives_back_the_plain_tree_as_it_was_left() {
    let mut editor = editor();
    let scratch = scratch(&mut editor);
    let mut spaces = Spaces::default();
    let one = add(&mut spaces, "/src/one");
    spaces.adopt(one);
    spaces.turn_off(&mut editor, scratch).unwrap();
    let file = editor.add_buffer(Buffer::from_text("plain.rs", "plain\ntext\n"));
    editor.split_window(Way::Down, false).unwrap();
    editor.show(file);
    editor.current_mut().0.selections = SelectionSet::new(6);
    let before = layout(&editor);

    spaces.turn_on(&mut editor, scratch).unwrap();
    assert_eq!(shown(&editor), ["a.rs"], "the spaces side's own tree");
    spaces.turn_off(&mut editor, scratch).unwrap();
    assert_eq!(layout(&editor), before);
}

#[test]
fn each_side_keeps_its_own_zoom() {
    let mut editor = editor();
    let scratch = scratch(&mut editor);
    let mut spaces = Spaces::default();
    let one = add(&mut spaces, "/src/one");
    spaces.adopt(one);
    editor.split_window(Way::Down, false).unwrap();
    let split = ids(&editor);
    assert_eq!(spaces.zoom(&mut editor).map(|(zoom, _)| zoom), Ok(Zoom::In));

    spaces.turn_off(&mut editor, scratch).unwrap();
    assert!(spaces.kept().is_empty(), "the plain side has no zoom yet");
    editor.split_window(Way::Across, false).unwrap();
    let plain = ids(&editor);
    assert_eq!(spaces.zoom(&mut editor).map(|(zoom, _)| zoom), Ok(Zoom::In));

    spaces.turn_on(&mut editor, scratch).unwrap();
    assert_eq!(ids(&editor).len(), 1, "still zoomed");
    assert_eq!(
        spaces.zoom(&mut editor).map(|(zoom, _)| zoom),
        Ok(Zoom::Out)
    );
    assert_eq!(ids(&editor), split);

    spaces.turn_off(&mut editor, scratch).unwrap();
    assert_eq!(
        spaces.zoom(&mut editor).map(|(zoom, _)| zoom),
        Ok(Zoom::Out)
    );
    assert_eq!(ids(&editor), plain);
}

#[test]
fn with_no_space_in_front_the_frames_tree_and_zoom_wait_for_spaces_on() {
    let mut editor = editor();
    let scratch = scratch(&mut editor);
    let mut spaces = Spaces::default();
    editor.split_window(Way::Down, false).unwrap();
    let split = ids(&editor);
    assert_eq!(spaces.zoom(&mut editor).map(|(zoom, _)| zoom), Ok(Zoom::In));

    spaces.turn_off(&mut editor, scratch).unwrap();
    assert!(spaces.kept().is_empty());
    spaces.turn_on(&mut editor, scratch).unwrap();
    assert_eq!(spaces.current(), None);
    assert_eq!(
        spaces.zoom(&mut editor).map(|(zoom, _)| zoom),
        Ok(Zoom::Out)
    );
    assert_eq!(ids(&editor), split);
}

#[test]
fn a_prompt_open_refuses_both_ways_and_changes_nothing() {
    let mut editor = editor();
    let scratch = scratch(&mut editor);
    let mut spaces = Spaces::default();
    let one = add(&mut spaces, "/src/one");
    spaces.adopt(one);
    editor
        .open_completion("Space: ", "space", std::sync::Arc::from([]))
        .unwrap();
    let before = ids(&editor);
    assert_eq!(spaces.turn_off(&mut editor, scratch), Err(Refused));
    assert_eq!((ids(&editor), spaces.is_off()), (before, false));
    let _ = editor.quit();
    spaces.turn_off(&mut editor, scratch).unwrap();
    let plain = ids(&editor);
    editor
        .open_completion("Space: ", "space", std::sync::Arc::from([]))
        .unwrap();
    assert_eq!(spaces.turn_on(&mut editor, scratch), Err(Refused));
    assert_eq!((ids(&editor), spaces.is_off()), (plain, true));
    assert_eq!(spaces.current(), None);
}

#[test]
fn nothing_enters_or_adopts_a_space_while_off() {
    let mut editor = editor();
    let scratch = scratch(&mut editor);
    let mut spaces = Spaces::default();
    let one = add(&mut spaces, "/src/one");
    let two = add(&mut spaces, "/src/two");
    spaces.adopt(one);
    spaces.turn_off(&mut editor, scratch).unwrap();
    let plain = ids(&editor);
    let file = editor.add_buffer(Buffer::from_text("two.rs", "2"));
    spaces.showed(two, None, Some(file));
    spaces.enter(&mut editor, two).unwrap();
    spaces.adopt(two);
    assert!(!spaces.adopt_instead(two));
    assert_eq!((spaces.current(), ids(&editor)), (None, plain));
    spaces.turn_on(&mut editor, scratch).unwrap();
    assert_eq!(spaces.current(), Some(one), "back to the space left");
}

#[test]
fn a_buffer_killed_while_its_side_is_away_is_settled_on_the_way_back() {
    let mut editor = editor();
    let scratch = scratch(&mut editor);
    let mut spaces = Spaces::default();
    let one = add(&mut spaces, "/src/one");
    spaces.adopt(one);
    let file = editor.add_buffer(Buffer::from_text("gone.rs", "gone\n"));
    editor.split_window(Way::Across, false).unwrap();
    editor.show(file);
    spaces.turn_off(&mut editor, scratch).unwrap();
    editor.kill_buffer(file);
    spaces.turn_on(&mut editor, scratch).unwrap();
    let names = shown(&editor);
    assert_eq!(names.len(), 2, "the window stays");
    assert!(!names.iter().any(|name| name == "gone.rs"));
}

#[test]
fn a_start_with_spaces_off_keeps_the_frames_tree_as_the_plain_sides() {
    let mut editor = editor();
    let scratch = scratch(&mut editor);
    let mut spaces = Spaces::default();
    let one = add(&mut spaces, "/src/one");
    spaces.adopt(one);
    editor.split_window(Way::Down, false).unwrap();
    let frame = layout(&editor);
    spaces.start_off();
    assert_eq!((spaces.is_off(), spaces.current()), (true, None));
    assert_eq!(layout(&editor), frame, "nothing moves");

    // The space adopted as the record was read is entered as for the first time.
    let file = editor.add_buffer(Buffer::from_text("one.rs", "1"));
    spaces.showed(one, None, Some(file));
    spaces.turn_on(&mut editor, scratch).unwrap();
    assert_eq!(shown(&editor), ["one.rs"]);
    assert_eq!(spaces.current(), Some(one));
    spaces.turn_off(&mut editor, scratch).unwrap();
    assert_eq!(layout(&editor), frame);
}

#[test]
fn a_start_with_spaces_off_and_no_space_turns_on_to_scratch_alone() {
    let mut editor = editor();
    let scratch = scratch(&mut editor);
    let mut spaces = Spaces::default();
    spaces.start_off();
    spaces.turn_on(&mut editor, scratch).unwrap();
    assert_eq!(shown(&editor), [SCRATCH]);
    assert_eq!(spaces.current(), None);
}

#[test]
fn a_restart_that_carries_spaces_on_takes_back_a_start_off() {
    let mut editor = editor();
    let scratch = scratch(&mut editor);
    let mut spaces = Spaces::default();
    let one = add(&mut spaces, "/src/one");
    spaces.adopt(one);
    spaces.start_off();
    editor.split_window(Way::Down, false).unwrap();
    let frame = layout(&editor);
    spaces.start_on();
    assert_eq!((spaces.is_off(), spaces.current()), (false, None));
    assert_eq!(
        layout(&editor),
        frame,
        "the frame's tree is the spaces side's"
    );

    // A space is adopted as at any start, and the plain side starts from *scratch*.
    spaces.adopt(one);
    assert_eq!(spaces.current(), Some(one));
    spaces.turn_off(&mut editor, scratch).unwrap();
    assert_eq!(shown(&editor), [SCRATCH]);
    spaces.turn_on(&mut editor, scratch).unwrap();
    assert_eq!(layout(&editor), frame);
}

/// Each side keeps its own browser area (ADR 0234): empty the first time a side comes in,
/// and as it was left after.
#[test]
fn each_side_keeps_its_own_browser_area() {
    let mut editor = editor();
    editor.set_frame_size(oso_core::frame::FrameSize {
        rows: 30,
        columns: 120,
    });
    let scratch = scratch(&mut editor);
    let mut spaces = Spaces::default();
    let one = add(&mut spaces, "/src/one");
    spaces.adopt(one);
    let page = editor.add_page_buffer("*web: spaces*");
    let on = editor.place_page(page).unwrap().window();

    spaces.turn_off(&mut editor, scratch).unwrap();
    assert!(!editor.area_shown(), "the plain side's area starts empty");
    let page = editor.add_page_buffer("*web: plain*");
    let off = editor.place_page(page).unwrap().window();
    editor.set_area_shown(false);

    spaces.turn_on(&mut editor, scratch).unwrap();
    assert_eq!(editor.area_windows(), [on]);
    spaces.turn_off(&mut editor, scratch).unwrap();
    assert!(!editor.area_shown(), "hidden as it was left");
    assert!(editor.set_area_shown(true));
    assert_eq!(editor.area_windows(), [off]);
}

/// Opens a file called `name` in space `at`, beside `session`, as its agent's `open` does.
fn open_away(
    editor: &mut Editor,
    spaces: &mut Spaces,
    at: usize,
    (name, session): (&str, BufferId),
) {
    let file = editor.add_buffer(Buffer::from_text(name, "n"));
    let visit = spaces.visit(editor, at).unwrap();
    show_beside_session(editor, file, Some(session), |id| id == session);
    spaces.end_visit(editor, visit);
}

#[test]
fn a_file_opened_while_off_waits_in_its_space_and_the_frame_stays() {
    let mut editor = editor();
    let scratch = scratch(&mut editor);
    let (mut spaces, one, two, session) = two_spaces(&mut editor);
    let ones = editor.add_buffer(Buffer::from_text("*claude: one*", "c"));
    editor.split_window(Way::Down, false).unwrap();
    editor.show(ones);
    let before = shown(&editor);
    assert_eq!(before, ["*claude: one*", "a.rs"]);
    spaces.turn_off(&mut editor, scratch).unwrap();
    editor.split_window(Way::Across, false).unwrap();
    let plain = layout(&editor);

    // For the space that was in front, and for another.
    open_away(&mut editor, &mut spaces, one, ("one.md", ones));
    open_away(&mut editor, &mut spaces, two, ("two.md", session));
    assert_eq!(layout(&editor), plain, "nothing in the frame moved");
    assert_eq!((spaces.is_off(), spaces.current()), (true, None));

    for _ in 0..2 {
        spaces.turn_on(&mut editor, scratch).unwrap();
        assert_eq!(spaces.current(), Some(one));
        assert_eq!(shown(&editor), ["*claude: one*", "one.md"]);
        assert_eq!(editor.shown(editor.window()).name(), "one.md");
        spaces.turn_off(&mut editor, scratch).unwrap();
        assert_eq!(layout(&editor), plain);
    }
    spaces.turn_on(&mut editor, scratch).unwrap();
    spaces.enter(&mut editor, two).unwrap();
    assert_eq!(shown(&editor), ["*claude: two*", "two.md"]);
}

/// A start with spaces off has no space to go back to: the one adopted as they come on shows
/// the file its session opened meanwhile, not `*scratch*`.
#[test]
fn a_file_opened_after_a_start_with_spaces_off_shows_as_its_space_is_adopted() {
    let mut editor = editor();
    let scratch = scratch(&mut editor);
    let mut spaces = Spaces::default();
    spaces.start_off();
    let one = add(&mut spaces, "/src/one");
    let session = editor.add_buffer(Buffer::from_text("*claude: one*", "c"));
    open_away(&mut editor, &mut spaces, one, ("one.md", session));
    spaces.turn_on(&mut editor, scratch).unwrap();
    assert_eq!(shown(&editor), [SCRATCH]);
    editor.ask("Question?", "save-buffer").unwrap();
    assert_eq!(spaces.adopt_own(&mut editor, one), Err(Refused));
    assert_eq!(spaces.current(), None);
    let _ = editor.quit();
    spaces.adopt_own(&mut editor, one).unwrap();
    assert_eq!(spaces.current(), Some(one));
    assert_eq!(shown(&editor), ["*claude: one*", "one.md"]);
}

/// The person's own windows, from before any space, stay as a space adopts them, though its
/// session opened a file while spaces were off.
#[test]
fn the_persons_windows_from_before_any_space_stay_as_one_is_adopted() {
    let mut editor = editor();
    let scratch = scratch(&mut editor);
    let mut spaces = Spaces::default();
    editor.split_window(Way::Down, false).unwrap();
    let before = layout(&editor);
    spaces.turn_off(&mut editor, scratch).unwrap();
    let one = add(&mut spaces, "/src/one");
    let session = editor.add_buffer(Buffer::from_text("*claude: one*", "c"));
    open_away(&mut editor, &mut spaces, one, ("one.md", session));
    spaces.turn_on(&mut editor, scratch).unwrap();
    spaces.adopt_own(&mut editor, one).unwrap();
    assert_eq!(layout(&editor), before);
    assert_eq!(spaces.current(), Some(one));
}
