//! Tests of a float's motion as a function of time, and of when it starts and ends.
//!
//! Must not depend on: a clock, the window or the renderer's drawing.

use std::time::{Duration, Instant};

use oso_core::editor::Editor;
use oso_core::frame::{CellRect, Way};
use oso_core::window::WindowId;
use oso_render::{Bands, Layer, Lift, Pane, PaneContent, PaneId, PaneRows, Rules};

use super::{FADE, FIRST, Group, Motion, OPEN, REOPEN, RISE, opening};

fn pane(layer: Layer) -> Pane<'static> {
    Pane {
        id: PaneId(1),
        region: CellRect {
            row: 0,
            column: 0,
            rows: 1,
            columns: 1,
        },
        layer,
        origin: None,
        background: None,
        panel: None,
        bands: Bands::NONE,
        rules: Rules::NONE,
        rows: PaneRows::Grid,
        content: PaneContent::Lines(&[]),
        dim: 0.0,
        lift: Lift::NONE,
    }
}

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

/// A frame at `now` that shows floats of `groups`, presented: how each is drawn, and whether
/// another frame is due.
fn frame(motion: &mut Motion, now: Instant, groups: &[Group]) -> (Vec<Lift>, bool) {
    motion.begin_frame(now, true);
    let lifts = groups.iter().map(|&group| {
        let mut panes = [pane(Layer::FLOAT)];
        motion.draw(group, &mut panes);
        panes[0].lift
    });
    let lifts = lifts.collect();
    (lifts, motion.end_frame(now, true))
}

#[test]
fn a_float_fades_in_and_rises_fast_at_first() {
    let start = opening(Duration::ZERO);
    assert_eq!((start.opacity, start.down), (0.0, RISE));
    let half = opening(OPEN / 2);
    assert!((half.opacity - 0.875).abs() < 1e-4, "{half:?}");
    assert!((half.down - RISE / 8.0).abs() < 1e-4, "{half:?}");
    assert_eq!(opening(OPEN), Lift::NONE);
    assert_eq!(opening(OPEN * 9), Lift::NONE);
}

#[test]
fn the_first_frame_shows_something_and_frames_come_until_the_float_is_in_its_place() {
    let (mut motion, start) = (Motion::default(), Instant::now());
    let (lifts, more) = frame(&mut motion, start, &[Group::Keys]);
    assert_eq!((lifts[0], more), (opening(FIRST), true));
    assert!(lifts[0].opacity > 0.15);
    // Whatever keys came between, it goes on from when it began.
    let (lifts, more) = frame(&mut motion, start + ms(50), &[Group::Keys]);
    assert_eq!((lifts[0], more), (opening(FIRST + ms(50)), true));
    let (lifts, more) = frame(&mut motion, start + OPEN, &[Group::Keys]);
    assert_eq!((lifts[0], more), (Lift::NONE, false));
    let (lifts, more) = frame(&mut motion, start + ms(5000), &[Group::Keys]);
    assert_eq!((lifts[0], more), (Lift::NONE, false), "it stays");
}

#[test]
fn with_motion_off_the_first_frame_is_the_last() {
    let (mut motion, now) = (Motion::default(), Instant::now());
    let mut panes = [pane(Layer::FLOAT)];
    motion.begin_frame(now, false);
    motion.draw(Group::Keys, &mut panes);
    assert_eq!(panes[0].lift, Lift::NONE);
    assert!(!motion.end_frame(now, true));
    // Turned on while the float is up, it does not move.
    assert_eq!(
        frame(&mut motion, now + ms(8), &[Group::Keys]),
        (vec![Lift::NONE], false)
    );
}

#[test]
fn turned_off_while_a_float_opens_it_is_in_its_place_at_once() {
    let (mut motion, now) = (Motion::default(), Instant::now());
    assert!(frame(&mut motion, now, &[Group::Keys]).1);
    let mut panes = [pane(Layer::FLOAT)];
    motion.begin_frame(now + ms(8), false);
    motion.draw(Group::Keys, &mut panes);
    assert_eq!(panes[0].lift, Lift::NONE);
    assert!(!motion.end_frame(now + ms(8), true));
}

#[test]
fn a_float_opens_at_once_soon_after_one_of_its_group_and_moves_later() {
    let start = Instant::now();
    for (after, moves) in [(REOPEN - ms(1), false), (REOPEN, true)] {
        let mut motion = Motion::default();
        frame(&mut motion, start, &[Group::Point]);
        frame(&mut motion, start + ms(1000), &[Group::Point]);
        let gone = start + ms(2000);
        assert!(!frame(&mut motion, gone, &[]).1);
        // Another group's has a clock of its own.
        let (lifts, more) = frame(&mut motion, gone + after, &[Group::Point, Group::KeyList]);
        assert_eq!(lifts[0] != Lift::NONE, moves, "{after:?}");
        assert!(more && lifts[1] != Lift::NONE);
    }
}

#[test]
fn a_float_that_goes_while_it_opens_leaves_no_frame_due() {
    let (mut motion, now) = (Motion::default(), Instant::now());
    assert!(frame(&mut motion, now, &[Group::Keys]).1);
    assert!(!frame(&mut motion, now + ms(8), &[]).1);
}

#[test]
fn a_frame_not_presented_ends_the_motion() {
    let (mut motion, now) = (Motion::default(), Instant::now());
    assert!(frame(&mut motion, now, &[Group::Keys]).1);
    motion.begin_frame(now + ms(8), true);
    assert!(!motion.end_frame(now + ms(8), false));
    let (lifts, more) = frame(&mut motion, now + ms(16), &[Group::Keys]);
    assert_eq!((lifts[0], more), (Lift::NONE, false));
}

#[test]
fn a_tiled_pane_among_a_float_s_stays() {
    let mut motion = Motion::default();
    let mut panes = [pane(Layer::TILED), pane(Layer::FLOAT)];
    motion.begin_frame(Instant::now(), true);
    motion.draw(Group::Keys, &mut panes);
    assert_eq!(panes[0].lift, Lift::NONE);
    assert_ne!(panes[1].lift, Lift::NONE);
}

#[test]
fn a_float_over_a_live_page_is_not_drawn_and_begins_once_the_hold_ends() {
    let (mut motion, now) = (Motion::default(), Instant::now());
    for at in [0, 60] {
        let mut panes = [pane(Layer::TILED), pane(Layer::FLOAT)];
        motion.begin_frame(now + ms(at), true);
        motion.draw(Group::Keys, &mut panes);
        motion.hold(&mut panes);
        assert_eq!(panes[0].lift, Lift::NONE);
        assert_eq!(panes[1].lift.opacity.to_bits(), 0.0f32.to_bits());
        assert!(!motion.end_frame(now + ms(at), true), "no frame spins");
    }
    let (lifts, more) = frame(&mut motion, now + ms(100), &[Group::Keys]);
    assert_eq!((lifts[0], more), (opening(FIRST), true));
}

/// A frame at `now` without a toast, presented: how the last one is drawn, and whether another
/// frame is due.
fn without(motion: &mut Motion, now: Instant) -> (Option<Lift>, bool) {
    motion.begin_frame(now, true);
    let lift = motion.leaving(Group::Toast);
    (lift, motion.end_frame(now, true))
}

#[test]
fn a_toast_that_goes_fades_in_place_and_then_no_frame_is_due() {
    let (mut motion, now) = (Motion::default(), Instant::now());
    assert_eq!(without(&mut motion, now), (None, false), "there was none");
    frame(&mut motion, now, &[Group::Toast]);
    frame(&mut motion, now + ms(500), &[Group::Toast]);
    let gone = now + ms(1000);
    let (lift, more) = without(&mut motion, gone);
    let first = lift.unwrap();
    assert!(more && first.opacity > 0.9 && first.opacity < 1.0 && first.down == 0.0);
    let (lift, more) = without(&mut motion, gone + FADE / 2 - FIRST);
    assert!(more && (lift.unwrap().opacity - 0.5).abs() < 1e-3);
    assert_eq!(without(&mut motion, gone + FADE), (None, false));
}

#[test]
fn a_toast_that_comes_while_the_last_fades_rises_from_there() {
    let (mut motion, now) = (Motion::default(), Instant::now());
    frame(&mut motion, now, &[Group::Toast]);
    frame(&mut motion, now + ms(500), &[Group::Toast]);
    let gone = now + ms(1000);
    without(&mut motion, gone);
    let at = gone + FADE / 2 - FIRST;
    let (lifts, more) = frame(&mut motion, at, &[Group::Toast]);
    assert!(more && (lifts[0].opacity - 0.5).abs() < 1e-3, "{lifts:?}");
}

#[test]
fn a_toast_that_goes_while_it_opens_fades_from_where_it_was() {
    let (mut motion, now) = (Motion::default(), Instant::now());
    let (lifts, _) = frame(&mut motion, now, &[Group::Toast]);
    let (lift, _) = without(&mut motion, now + ms(8));
    assert!(lift.unwrap().opacity < lifts[0].opacity);
}

#[test]
fn a_toast_goes_at_once_with_motion_off_and_in_a_capture() {
    let (mut motion, now) = (Motion::default(), Instant::now());
    assert_eq!(motion.leaving(Group::Toast), None, "a capture's");
    frame(&mut motion, now, &[Group::Toast]);
    motion.begin_frame(now + ms(500), false);
    assert_eq!(motion.leaving(Group::Toast), None);
    assert!(!motion.end_frame(now + ms(500), true));
}

#[test]
fn a_toast_whose_picture_is_dropped_while_it_fades_leaves_no_frame_due() {
    let (mut motion, now) = (Motion::default(), Instant::now());
    frame(&mut motion, now, &[Group::Toast]);
    frame(&mut motion, now + ms(500), &[Group::Toast]);
    let gone = now + ms(1000);
    assert!(without(&mut motion, gone).1);
    // As when the window got another size: nothing asks how it fades any more.
    assert!(!frame(&mut motion, gone + ms(8), &[]).1);
    let (lifts, _) = frame(&mut motion, gone + REOPEN, &[Group::Toast]);
    assert_eq!(lifts[0], opening(FIRST), "the next opens as ever");
}

/// A frame at `now` that shows conversations with these composers, each hidden or not: how far their
/// lights are, and whether another frame is due.
fn lit(motion: &mut Motion, now: Instant, shown: &[(WindowId, bool)]) -> (Vec<Option<f32>>, bool) {
    motion.begin_frame(now, true);
    let lights = (shown.iter())
        .map(|&(composer, hidden)| motion.composer(composer, hidden).light)
        .collect();
    (lights, motion.end_frame(now, true))
}

/// The ids of two windows.
fn two() -> [WindowId; 2] {
    let mut editor = Editor::default();
    let other = editor.split_window(Way::Down, false).unwrap();
    [editor.window().id(), other]
}

#[test]
fn a_composer_shown_again_has_a_light_go_round_once() {
    let (mut motion, start, [one, other]) = (Motion::default(), Instant::now(), two());
    assert_eq!(
        lit(&mut motion, start, &[(one, false)]),
        (vec![None], false),
        "it was in sight"
    );
    assert_eq!(lit(&mut motion, start, &[(one, true)]), (vec![None], false));
    let shown = start + ms(1000);
    let (first, due) = lit(&mut motion, shown, &[(one, false), (other, false)]);
    assert!(
        first[0].is_some_and(|along| (0.0..0.1).contains(&along)),
        "{first:?}"
    );
    assert_eq!(
        (first[1], due),
        (None, true),
        "a window that comes has none"
    );
    let mut last = first[0];
    for at in [20, 200, 500, 880] {
        let (lights, due) = lit(&mut motion, shown + ms(at), &[(one, false), (other, false)]);
        assert!(lights[0] > last && due, "{at}: {lights:?}");
        last = lights[0];
    }
    let rest = lit(&mut motion, shown + ms(900), &[(one, false)]);
    assert_eq!(rest, (vec![None], false), "round");
    assert_eq!(
        lit(&mut motion, shown + ms(1200), &[(one, false)]),
        (vec![None], false)
    );
}

#[test]
fn a_composer_hidden_for_a_moment_or_with_motion_off_has_no_light() {
    let (mut motion, start, [one, _]) = (Motion::default(), Instant::now(), two());
    lit(&mut motion, start, &[(one, false)]);
    lit(&mut motion, start + ms(10), &[(one, true)]);
    assert_eq!(
        lit(&mut motion, start + ms(150), &[(one, false)]),
        (vec![None], false)
    );
    lit(&mut motion, start + ms(200), &[(one, true)]);
    // Off, as `[ui] motion` or the system's setting says.
    motion.begin_frame(start + ms(900), false);
    assert_eq!(motion.composer(one, false), Lift::NONE);
    assert!(!motion.end_frame(start + ms(900), true));
    // One that runs ends as it is hidden, and in a frame that was not presented.
    for (ends, at) in [(true, 1000), (false, 4000)] {
        lit(&mut motion, start + ms(at), &[(one, true)]);
        lit(&mut motion, start + ms(at + 1000), &[(one, false)]);
        if ends {
            assert_eq!(
                lit(&mut motion, start + ms(at + 1020), &[(one, true)]),
                (vec![None], false)
            );
        } else {
            motion.begin_frame(start + ms(at + 1020), true);
            assert!(motion.composer(one, false).light.is_some());
            assert!(!motion.end_frame(start + ms(at + 1020), false));
        }
    }
}

/// Hidden in the middle of its light and shown again: at once, it has none, not the rest of the first;
/// later, a new one from the start.
#[test]
fn a_composer_hidden_as_its_light_runs_has_a_new_one_or_none() {
    let (mut motion, start, [one, _]) = (Motion::default(), Instant::now(), two());
    lit(&mut motion, start, &[(one, true)]);
    let shown = start + ms(1000);
    let first = lit(&mut motion, shown, &[(one, false)]).0;
    assert!(lit(&mut motion, shown + ms(400), &[(one, false)]).0 > first);
    let none = (vec![None], false);
    assert_eq!(
        lit(&mut motion, shown + ms(420), &[(one, true)]),
        none,
        "it hides at once"
    );
    assert_eq!(
        lit(&mut motion, shown + ms(500), &[(one, false)]),
        none,
        "back at once"
    );
    assert_eq!(lit(&mut motion, shown + ms(520), &[(one, false)]), none);
    lit(&mut motion, shown + ms(540), &[(one, true)]);
    assert_eq!(
        lit(&mut motion, shown + ms(740), &[(one, false)]),
        (first, true),
        "from the start"
    );
}
