//! A browser area for each side (ADR 0253): a space switch, spaces off and a space's close swap
//! the areas as the trees, and a restart hands the sides' areas over.
//!
//! Must not depend on: `app` or `dispatch`; these drive an editor alone, with no window.

use oso_core::buffer::{Buffer, BufferId};
use oso_core::editor::{Editor, SCRATCH};

use super::super::tests::{add, editor};
use super::super::{AreaSide, Own, Spaces};

fn page(editor: &mut Editor, name: &str) -> BufferId {
    let buffer = editor.add_page_buffer(name);
    editor.place_page(buffer).expect("a page");
    buffer
}

/// The pages the frame's area shows, top to bottom, while it shows.
fn area(editor: &Editor) -> Vec<String> {
    (editor.area_windows().into_iter())
        .map(|id| editor.window_by_id(id).unwrap().buffer())
        .map(|buffer| editor.buffer(buffer).unwrap().name().to_owned())
        .collect()
}

#[test]
fn each_space_shows_its_own_area_and_one_never_shown_shows_none() {
    let mut editor = editor();
    let mut spaces = Spaces::default();
    let one = add(&mut spaces, "/src/one");
    let two = add(&mut spaces, "/src/two");
    spaces.adopt(one);
    page(&mut editor, "*web: a*");
    page(&mut editor, "*web: b*");

    spaces.enter(&mut editor, two).unwrap();
    assert!(!editor.area_shown(), "two never showed one");
    page(&mut editor, "*web: c*");
    editor.set_area_shown(false);

    spaces.enter(&mut editor, one).unwrap();
    assert_eq!(area(&editor), ["*web: a*", "*web: b*"]);
    spaces.enter(&mut editor, two).unwrap();
    assert!(!editor.area_shown(), "two's stays hidden");
    assert!(editor.set_area_shown(true));
    assert_eq!(area(&editor), ["*web: c*"]);
}

#[test]
fn spaces_off_has_its_own_area_and_on_gives_the_space_s_back() {
    let mut editor = editor();
    let scratch = editor.add_buffer(Buffer::new(SCRATCH));
    let mut spaces = Spaces::default();
    let one = add(&mut spaces, "/src/one");
    spaces.adopt(one);
    page(&mut editor, "*web: a*");
    assert_eq!(
        spaces.area_side(),
        AreaSide::Space(spaces.get(one).unwrap().id().clone())
    );

    spaces.turn_off(&mut editor, scratch).unwrap();
    assert_eq!(spaces.area_side(), AreaSide::Plain);
    assert!(!editor.area_shown());
    page(&mut editor, "*web: plain*");

    spaces.turn_on(&mut editor, scratch).unwrap();
    assert_eq!(area(&editor), ["*web: a*"]);
    spaces.turn_off(&mut editor, scratch).unwrap();
    assert_eq!(area(&editor), ["*web: plain*"]);
}

#[test]
fn a_closed_space_s_area_goes_with_it() {
    let mut editor = editor();
    let mut spaces = Spaces::default();
    let one = add(&mut spaces, "/src/one");
    let two = add(&mut spaces, "/src/two");
    spaces.adopt(one);
    page(&mut editor, "*web: a*");
    spaces.enter(&mut editor, two).unwrap();
    page(&mut editor, "*web: b*");

    // Closed while away: its area is dropped.
    spaces.archive(&mut editor, one, 3).unwrap();
    assert!(spaces.away_areas().is_empty());
    assert_eq!(area(&editor), ["*web: b*"]);

    // Closed in front, with no space left: the frame shows no space's area, which is empty.
    spaces.archive(&mut editor, two, 4).unwrap();
    assert_eq!(spaces.area_side(), AreaSide::NoSpace);
    assert!(!editor.area_shown());
    assert!(spaces.away_areas().is_empty());
}

#[test]
fn a_restart_hands_the_sides_away_over_and_they_come_back() {
    let mut editor = editor();
    let mut spaces = Spaces::default();
    let one = add(&mut spaces, "/src/one");
    let two = add(&mut spaces, "/src/two");
    spaces.adopt(one);
    page(&mut editor, "*web: a*");
    page(&mut editor, "*web: b*");
    spaces.enter(&mut editor, two).unwrap();
    let away = spaces.away_areas();
    let side = AreaSide::Space(spaces.get(one).unwrap().id().clone());
    assert_eq!(away.len(), 1);
    assert_eq!(
        (away[0].0.clone(), away[0].1.pages.len()),
        (side.clone(), 2)
    );

    // The new instance: the same spaces, but one adopted the frame as the record was read; its
    // carried area is kept all the same, and stays its own once two, the restart's front, takes
    // its place.
    let mut again = super::super::tests::editor();
    let mut taken = Spaces::default();
    let one = add(&mut taken, "/src/one");
    let two = add(&mut taken, "/src/two");
    taken.adopt(one);
    let pages: Vec<BufferId> = ["*web: a*", "*web: b*"]
        .iter()
        .map(|name| again.add_page_buffer(name))
        .collect();
    let layout = oso_core::editor::AreaLayout {
        pages,
        ..away[0].1.clone()
    };
    taken.keep_carried_area(&mut again, side.clone(), &layout);
    assert!(!again.area_shown(), "taken out of the frame");
    taken.keep_carried_area(&mut again, side.clone(), &layout);
    assert_eq!(taken.away_areas().len(), 1, "one area for a side");
    assert!(taken.adopt_instead(two));
    taken.enter(&mut again, one).unwrap();
    assert_eq!(area(&again), ["*web: a*", "*web: b*"]);
}

#[test]
fn a_side_left_with_no_area_keeps_none_from_before() {
    let mut editor = editor();
    let mut spaces = Spaces::default();
    let one = add(&mut spaces, "/src/one");
    let two = add(&mut spaces, "/src/two");
    spaces.adopt(one);
    page(&mut editor, "*web: a*");
    spaces.enter(&mut editor, two).unwrap();
    spaces.enter(&mut editor, one).unwrap();
    // One's pages are closed: its area is empty when it is left, and none comes back.
    let shown: Vec<_> = editor.area_windows();
    for window in shown {
        editor.select_window(window);
        let _ = editor.delete_window();
    }
    spaces.enter(&mut editor, two).unwrap();
    spaces.enter(&mut editor, one).unwrap();
    assert!(area(&editor).is_empty());
    assert!(spaces.away_areas().is_empty());
}

#[test]
fn a_space_entered_with_none_in_front_shows_its_own_area_over_an_empty_frame() {
    let mut editor = editor();
    let scratch = editor.add_buffer(Buffer::new(SCRATCH));
    let mut spaces = Spaces::default();
    let one = add(&mut spaces, "/src/one");
    let two = add(&mut spaces, "/src/two");
    spaces.adopt(one);
    spaces.enter(&mut editor, two).unwrap();
    page(&mut editor, "*web: b*");
    spaces.enter(&mut editor, one).unwrap();
    // Spaces off; one is closed meanwhile; back on, none is in front.
    spaces.turn_off(&mut editor, scratch).unwrap();
    spaces.archive(&mut editor, one, 3).unwrap();
    spaces.turn_on(&mut editor, scratch).unwrap();
    assert_eq!(spaces.area_side(), AreaSide::NoSpace);
    spaces.enter(&mut editor, two).unwrap();
    assert_eq!(area(&editor), ["*web: b*"]);
}

#[test]
fn a_new_space_made_with_none_in_front_starts_with_no_area() {
    let mut editor = editor();
    let mut spaces = Spaces::default();
    page(&mut editor, "*web: a*");
    assert_eq!(spaces.area_side(), AreaSide::NoSpace);
    spaces.set_aside_area(&mut editor);
    assert!(!editor.area_shown());
    let one = add(&mut spaces, "/src/one");
    spaces.adopt(one);
    assert!(!editor.area_shown());
    assert_eq!(spaces.away_areas()[0].0, AreaSide::NoSpace);
}

#[test]
fn a_side_s_key_is_read_back() {
    let id = super::super::SpaceId::from_random([7; 16]);
    for side in [AreaSide::Space(id), AreaSide::Plain, AreaSide::NoSpace] {
        assert_eq!(AreaSide::parse(side.key()), Some(side.clone()));
    }
    assert_eq!(AreaSide::parse("PLAIN"), None);
    assert_eq!(AreaSide::parse("07"), None);
}

#[test]
fn a_page_placed_in_a_space_away_shows_when_it_is_entered() {
    let mut editor = editor();
    let mut spaces = Spaces::default();
    let one = add(&mut spaces, "/src/one");
    let two = add(&mut spaces, "/src/two");
    spaces.adopt(one);
    page(&mut editor, "*web: a*");
    let side_one = spaces.area_side();
    spaces.enter(&mut editor, two).unwrap();
    let side_two = spaces.area_side();
    let before = editor.window().id();

    // Two never had an area, one had: each takes the page, and the frame stays two's.
    let b = editor.add_page_buffer("*web: b*");
    assert!(spaces.place_page_away(&mut editor, side_one, b).is_some());
    assert!(!editor.area_shown());
    assert_eq!(editor.window().id(), before);
    // The side in front is placed in the frame's area, not here.
    let c = editor.add_page_buffer("*web: c*");
    assert!(spaces.place_page_away(&mut editor, side_two, c).is_none());

    spaces.enter(&mut editor, one).unwrap();
    assert_eq!(area(&editor), ["*web: a*", "*web: b*"]);
}

#[test]
fn a_page_placed_in_a_side_with_no_area_makes_it_one() {
    let mut editor = editor();
    let mut spaces = Spaces::default();
    let one = add(&mut spaces, "/src/one");
    let two = add(&mut spaces, "/src/two");
    spaces.adopt(one);
    let side_two = AreaSide::Space(spaces.get(two).unwrap().id().clone());
    let b = editor.add_page_buffer("*web: b*");
    assert!(spaces.place_page_away(&mut editor, side_two, b).is_some());
    assert!(!editor.area_shown());
    spaces.enter(&mut editor, two).unwrap();
    assert_eq!(area(&editor), ["*web: b*"]);
}

#[test]
fn a_page_taken_from_a_side_leaves_the_other_s_windows_and_the_frame() {
    let mut editor = editor();
    let mut spaces = Spaces::default();
    let one = add(&mut spaces, "/src/one");
    let two = add(&mut spaces, "/src/two");
    spaces.adopt(one);
    let shared = editor.add_page_buffer("*web: shared*");
    editor.place_page(shared).unwrap();
    let side_two = AreaSide::Space(spaces.get(two).unwrap().id().clone());
    assert!(
        (spaces.place_page_away(&mut editor, side_two.clone(), shared)).is_some(),
        "both show it"
    );
    spaces.close_page_windows_away(&editor, &side_two, shared);
    assert_eq!(area(&editor), ["*web: shared*"], "the side in front does");
    spaces.enter(&mut editor, two).unwrap();
    assert!(!editor.area_shown(), "two's area had no other page");
    // A side with no area has nothing to take.
    spaces.close_page_windows_away(&editor, &AreaSide::Plain, shared);
}

#[test]
fn a_space_is_away_while_open_and_not_in_front_spaces_off_too() {
    let mut editor = editor();
    let scratch = editor.add_buffer(Buffer::new(SCRATCH));
    let mut spaces = Spaces::default();
    let one = add(&mut spaces, "/src/one");
    let two = add(&mut spaces, "/src/two");
    let three = add(&mut spaces, "/src/three");
    spaces.adopt(one);
    let side = |spaces: &Spaces, at: usize| AreaSide::Space(spaces.get(at).unwrap().id().clone());
    assert_eq!(spaces.away_side(one), None, "in front");
    assert_eq!(spaces.away_side(two), Some(side(&spaces, two)));
    spaces.archive(&mut editor, three, 1).unwrap();
    assert_eq!(spaces.away_side(three), None, "closed");
    assert_eq!(spaces.away_side(9), None, "no such space");
    spaces.turn_off(&mut editor, scratch).unwrap();
    // Spaces off: none is in front, the one that was included (ADR 0253, as amended).
    assert_eq!(spaces.away_side(one), Some(side(&spaces, one)));
    assert_eq!(spaces.away_side(two), Some(side(&spaces, two)));
    assert_eq!(spaces.away_side(three), None, "closed");
}

/// A session in no space has the windows and the area of spaces off (ADR 0194).
#[test]
fn the_plain_side_is_away_while_a_space_is_in_front_and_keeps_a_page_shown_there() {
    let mut editor = editor();
    let scratch = editor.add_buffer(Buffer::new(SCRATCH));
    let mut spaces = Spaces::default();
    let one = add(&mut spaces, "/src/one");
    spaces.adopt(one);
    let side = spaces.away_side(Own::Plain).unwrap();
    assert_eq!(side, AreaSide::Plain);
    let buffer = editor.add_page_buffer("*web: a*");
    assert!(spaces.place_page_away(&mut editor, side, buffer).is_some());
    assert!(!editor.area_shown(), "the space's area stays empty");
    spaces.turn_off(&mut editor, scratch).unwrap();
    assert_eq!(area(&editor), ["*web: a*"]);
    assert_eq!(spaces.away_side(Own::Plain), None, "at home, spaces off");
    spaces.turn_on(&mut editor, scratch).unwrap();
    spaces.enter_none(&mut editor, scratch).unwrap();
    assert_eq!(spaces.away_side(Own::Plain), None, "at home, none in front");
    assert!(spaces.away_side(one).is_some(), "and the space is away");
}

#[test]
fn a_page_placed_while_spaces_are_off_waits_in_its_space_s_area() {
    let mut editor = editor();
    let scratch = editor.add_buffer(Buffer::new(SCRATCH));
    let mut spaces = Spaces::default();
    let one = add(&mut spaces, "/src/one");
    let two = add(&mut spaces, "/src/two");
    spaces.adopt(one);
    page(&mut editor, "*web: a*");
    spaces.turn_off(&mut editor, scratch).unwrap();
    for (at, name) in [(one, "*web: b*"), (two, "*web: c*")] {
        let buffer = editor.add_page_buffer(name);
        let side = spaces.away_side(at).unwrap();
        assert!(spaces.place_page_away(&mut editor, side, buffer).is_some());
    }
    assert!(!editor.area_shown(), "the plain side's area stays empty");
    spaces.turn_on(&mut editor, scratch).unwrap();
    assert_eq!(area(&editor), ["*web: a*", "*web: b*"]);
    spaces.turn_off(&mut editor, scratch).unwrap();
    assert!(!editor.area_shown());
    spaces.turn_on(&mut editor, scratch).unwrap();
    spaces.enter(&mut editor, two).unwrap();
    assert_eq!(area(&editor), ["*web: c*"]);
}

/// Oso started with spaces off, so that none was in front as they came on: the space adopted
/// then shows the page its session put there.
#[test]
fn a_page_placed_after_a_start_with_spaces_off_shows_as_its_space_is_adopted() {
    let mut editor = editor();
    let scratch = editor.add_buffer(Buffer::new(SCRATCH));
    let mut spaces = Spaces::default();
    spaces.start_off();
    let one = add(&mut spaces, "/src/one");
    let buffer = editor.add_page_buffer("*web: b*");
    let side = spaces.away_side(one).unwrap();
    assert!(spaces.place_page_away(&mut editor, side, buffer).is_some());
    spaces.turn_on(&mut editor, scratch).unwrap();
    assert!(!editor.area_shown(), "no space in front yet");
    spaces.adopt_own(&mut editor, one).unwrap();
    assert_eq!(area(&editor), ["*web: b*"]);
}

/// A page the person killed while its side was away: its window there shows another page of that
/// side's, and an area with none is empty as it comes back (ADR 0234, amended 2026-12-28).
#[test]
fn a_page_killed_leaves_its_window_in_another_space_s_area_on_that_space_s_page() {
    let mut editor = editor();
    let mut spaces = Spaces::default();
    let one = add(&mut spaces, "/src/one");
    let two = add(&mut spaces, "/src/two");
    spaces.adopt(one);
    let a = page(&mut editor, "*web: a*");
    editor.select_window(editor.area_windows()[0]);
    let both = editor.add_page_buffer("*web: both*");
    editor.show(both);
    let side_one = spaces.area_side();
    spaces.enter(&mut editor, two).unwrap();
    editor.place_page(both).unwrap();
    editor.kill_by_person(both, false).unwrap();
    assert!(!editor.area_shown(), "two has no other");
    spaces.refill_areas(&editor, both, |side| {
        let pages = if *side == side_one {
            vec![a]
        } else {
            Vec::new()
        };
        (pages.into_iter())
            .map(|buffer| oso_core::editor::AreaPage {
                buffer,
                elsewhere: None,
                opened: true,
            })
            .collect()
    });
    spaces.enter(&mut editor, one).unwrap();
    assert_eq!(area(&editor), ["*web: a*"]);
}
