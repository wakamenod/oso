//! The finger's way: what goes to the device for presses, drags, turns of the wheel and ends.
//!
//! Must not depend on: a window, a thread or a helper.

use std::time::{Duration, Instant};

use oso_core::editor::Editor;
use oso_device::message::{Finger, Point};
use oso_render::DeviceFrame;

use super::super::which::{AvdId, DeviceId, Udid};
use super::{
    EDGE, HAIR, PHONE_STEP, REST, STIRS, Sent, TABLET_STEP, Target, Touch, on_screen, point,
};

/// A screen of 200 x 400 pixels, 100 from the pane's left and 50 from its top.
const FRAME: DeviceFrame = DeviceFrame {
    screen: [100, 50, 200, 400],
};
const MIDDLE: (f64, f64) = (200.0, 250.0);

fn target(run: u64) -> Target {
    let editor = Editor::default();
    Target {
        id: DeviceId::Simulator(Udid::parse("0A1B2C3D-0000-4000-8000-00000000000A").unwrap()),
        run,
        shape: (300, 600),
        buffer: editor.tiled().0.buffer(),
        window: editor.tiled().0.id(),
    }
}

/// The finger, and what went to the device.
#[derive(Default)]
struct Test {
    touch: Touch,
    sent: Vec<Sent>,
}

impl Test {
    fn press(&mut self, place: (f64, f64)) {
        let at = point(FRAME, place);
        self.touch
            .presses(target(1), at, &mut |sent| self.sent.push(sent));
    }

    fn drag(&mut self, place: (f64, f64), now: Instant) {
        let at = point(FRAME, place);
        self.touch.drags(at, now, &mut |sent| self.sent.push(sent));
    }

    /// Does what is due by itself, each at its time, until `until`; and when that was.
    fn rest(&mut self, until: Instant) -> Vec<Instant> {
        let due = |touch: &Touch| touch.wakes().filter(|due| *due <= until);
        let mut dues = Vec::new();
        while let Some(now) = due(&self.touch) {
            self.touch.rests(now, &mut |sent| self.sent.push(sent));
            dues.push(now);
        }
        dues
    }

    fn lift(&mut self) {
        self.touch.lifts(&mut |sent| self.sent.push(sent));
    }

    fn wheel(&mut self, run: u64, pointer: (f64, f64), down: f64, now: Instant) {
        self.touch.wheels(
            target(run),
            (FRAME, pointer),
            (0.0, down),
            now,
            &mut |sent| self.sent.push(sent),
        );
    }

    /// What went since the last look: the run, the finger, and how far down the screen it was,
    /// in its pixels.
    fn went(&mut self) -> Vec<(u64, Finger, u32)> {
        (self.sent.drain(..))
            .map(|sent| {
                let down = f64::from(sent.at.y) / f64::from(u16::MAX) * 400.0;
                (sent.run, sent.finger, down.round() as u32)
            })
            .collect()
    }
}

#[test]
fn a_place_is_a_point_of_the_screen_inside_the_frame_and_of_nothing_beside_it() {
    let at = |x, y| on_screen(FRAME, (x, y));
    assert_eq!(at(100.0, 50.0), Some(Point { x: 0, y: 0 }));
    let middle = Some(Point {
        x: 32_768,
        y: 32_768,
    });
    assert_eq!(at(200.0, 250.0), middle);
    for (x, y) in [
        (99.9, 60.0),
        (300.0, 60.0),
        (150.0, 49.9),
        (150.0, 450.0),
        (f64::NAN, 60.0),
        (-1e300, f64::INFINITY),
    ] {
        assert_eq!(at(x, y), None, "{x} {y}");
    }
    // A drag past the edge stays at it, whatever the pointer's numbers are.
    let max = u16::MAX;
    for (place, (x, y)) in [
        ((-1e300, 1e300), (0, max)),
        ((f64::INFINITY, f64::NEG_INFINITY), (max, 0)),
        ((f64::NAN, 9999.0), (0, max)),
    ] {
        assert_eq!(point(FRAME, place), Point { x, y }, "{place:?}");
    }
}

#[test]
fn a_click_is_down_and_up_and_a_drag_goes_between() {
    let mut test = Test::default();
    test.press(MIDDLE);
    test.lift();
    assert_eq!(test.went(), [(1, Finger::Down, 200), (1, Finger::Up, 200)]);
    test.press(MIDDLE);
    let now = Instant::now();
    test.drag((200.0, 300.0), now);
    // In the same place nothing more goes.
    test.drag((200.0, 300.0), now);
    test.drag((200.0, 9000.0), now);
    test.lift();
    let way = [
        (1, Finger::Down, 200),
        (1, Finger::Moves, 250),
        (1, Finger::Moves, 400),
        (1, Finger::Up, 400),
    ];
    assert_eq!(test.went(), way);
    // It is up: nothing more comes of the button.
    test.drag(MIDDLE, now);
    test.lift();
    assert!(test.went().is_empty());
}

#[test]
fn a_press_whose_end_got_lost_is_ended_by_the_next() {
    let mut test = Test::default();
    test.press(MIDDLE);
    test.press((200.0, 150.0));
    let way = [
        (1, Finger::Down, 200),
        (1, Finger::Up, 200),
        (1, Finger::Down, 100),
    ];
    assert_eq!(test.went(), way);
}

#[test]
fn a_small_turn_of_the_wheel_never_puts_the_finger_down() {
    let (mut test, now) = (Test::default(), Instant::now());
    test.wheel(1, MIDDLE, 5.0, now);
    test.wheel(1, MIDDLE, -5.0, now);
    // One more after a rest is not added to those before.
    test.wheel(1, MIDDLE, 5.0, now + REST);
    test.wheel(1, MIDDLE, 5.0, now + REST * 2);
    assert!(test.went().is_empty() && test.touch.wakes().is_none());
}

#[test]
fn the_wheel_drags_under_the_pointer_until_it_rests() {
    let (mut test, now) = (Test::default(), Instant::now());
    // Turned slowly: one finger, which goes along with every turn. The pointer stays where it was.
    for turn in 0..10 {
        test.wheel(1, MIDDLE, 4.0, now + STIRS * turn);
    }
    let went = test.went();
    assert_eq!(went[0], (1, Finger::Down, 200));
    let way: Vec<u32> = went[1..].iter().map(|(_, _, down)| *down).collect();
    assert_eq!(way, [207, 212, 216, 220, 224, 228, 232, 236, 240]);
    assert!(went[1..].iter().all(|(_, does, _)| *does == Finger::Moves));
    let later = now + STIRS * 10;
    test.wheel(1, MIDDLE, -20.0, later);
    assert_eq!(test.went(), [(1, Finger::Moves, 220)]);
    assert_eq!(test.rest(later + REST).last(), Some(&(later + REST)));
    let went = test.went();
    let (up, stirs) = went.split_last().unwrap();
    assert_eq!(*up, (1, Finger::Up, 220));
    assert_eq!(stirs.len(), 6, "{stirs:?}");
    assert!(test.touch.wakes().is_none());
}

#[test]
fn the_wheels_finger_rests_at_the_edge_and_goes_on_under_the_pointer_with_what_turned_meanwhile() {
    let (mut test, now) = (Test::default(), Instant::now());
    let first = (400.0 * EDGE).round() as u32;
    // The pointer is at the very top, and the wheel turns far up.
    let start = now.checked_sub(STIRS * 3).unwrap();
    test.wheel(1, (200.0, 51.0), 25.0, start);
    test.rest(start + STIRS * 2);
    test.wheel(1, (200.0, 51.0), -5000.0, now);
    let way = [
        (1, Finger::Down, first),
        (1, Finger::Moves, first + 7),
        (1, Finger::Moves, first + 14),
        (1, Finger::Moves, first + 25),
        (1, Finger::Moves, first),
    ];
    assert_eq!(test.went(), way);
    // It turns on: the finger waits at the edge no longer for that.
    test.wheel(1, MIDDLE, 15.0, now + REST / 2);
    test.wheel(1, MIDDLE, 5.0, now + REST - Duration::from_millis(1));
    assert!(test.went().is_empty());
    let next = now + REST + Duration::from_millis(5);
    test.wheel(1, MIDDLE, 10.0, next);
    let way = [(1, Finger::Up, first), (1, Finger::Down, 200)];
    assert_eq!(test.went(), way);
    test.rest(next + STIRS * 3);
    let way = [207, 214, 230].map(|down| (1, Finger::Moves, down));
    assert_eq!(test.went(), way);
    // The same if the finger came up in between, and nothing of it later.
    let next = next + STIRS * 4;
    test.wheel(1, MIDDLE, -5000.0, next);
    let edge = next + STIRS * 8;
    test.rest(edge);
    test.wheel(1, MIDDLE, 20.0, edge);
    test.rest(edge + REST);
    assert_eq!(test.went().last(), Some(&(1, Finger::Up, first)));
    let mut later = Test {
        touch: std::mem::take(&mut test.touch),
        ..Test::default()
    };
    later.wheel(1, MIDDLE, 5.0, edge + REST * 2);
    assert!(later.went().is_empty());
}

#[test]
fn a_wheels_finger_waits_goes_two_steps_past_a_tap_and_then_the_whole_rest_of_a_short_way() {
    let (mut test, now) = (Test::default(), Instant::now());
    test.wheel(1, MIDDLE, 20.0, now);
    // Its first step is seen by itself, and so not sent with the down.
    assert_eq!(test.went(), [(1, Finger::Down, 200)]);
    // What turns before the rest is due goes with it, in one move.
    test.wheel(1, MIDDLE, 10.0, now + STIRS / 2);
    assert!(test.went().is_empty());
    for (nth, down) in [(1, 207), (2, 214), (3, 230)] {
        assert_eq!(test.rest(now + STIRS * nth), [now + STIRS * nth]);
        assert_eq!(test.went(), [(1, Finger::Moves, down)]);
    }
    // Then the turns go at once, and its end is due only after its last move.
    test.wheel(1, MIDDLE, -25.0, now + STIRS * 7 / 2);
    assert_eq!(test.went(), [(1, Finger::Moves, 205)]);
    test.rest(now + REST * 3);
    assert_eq!(test.went().last(), Some(&(1, Finger::Up, 205)));

    // A turn after a step was due, which nothing did in between: that step is not lost, and not longer.
    let now = now + REST * 4;
    test.wheel(1, MIDDLE, 20.0, now);
    test.wheel(1, MIDDLE, 10.0, now + REST * 2);
    let way = [(1, Finger::Down, 200), (1, Finger::Moves, 207)];
    assert_eq!(test.went(), way);
    let end = now + REST * 3 + STIRS * 2;
    assert_eq!(test.rest(end).last(), Some(&end), "it rests before its end");
    assert_eq!(test.went().last(), Some(&(1, Finger::Up, 230)));
}

#[test]
fn a_turn_back_before_the_first_step_is_no_tap() {
    let (mut test, now) = (Test::default(), Instant::now());
    test.wheel(1, MIDDLE, 10.0, now);
    test.wheel(1, MIDDLE, -10.0, now + STIRS / 2);
    test.rest(now + STIRS * 2);
    let way = [
        (1, Finger::Down, 200),
        (1, Finger::Moves, 207),
        (1, Finger::Moves, 200),
    ];
    assert_eq!(test.went(), way);
}

#[test]
fn a_fast_wheel_goes_as_far_as_the_edge_and_close_to_one_it_never_only_taps() {
    let (top, end) = ((400.0 * EDGE).round() as u32, 400 - (400.0 * EDGE) as u32);
    for (from, by, way) in [
        (250.0, 5000.0, [200, 207, end]),
        (250.0, -5000.0, [200, 193, top]),
        // The pointer is at the very edge the finger goes to: it begins a step before it.
        (51.0, -60.0, [top + 7, top, top]),
        (449.0, 60.0, [end - 7, end, end]),
    ] {
        let (mut test, now) = (Test::default(), Instant::now());
        test.wheel(1, (200.0, from), by, now);
        test.rest(now + REST * 3);
        let went = test.went();
        let [down, step, .., up] = went.as_slice() else {
            panic!("{went:?}");
        };
        let of = |(_, does, at): (u64, Finger, u32)| (does, at);
        assert_eq!(of(*down), (Finger::Down, way[0]), "{from} {by}");
        assert_eq!(of(*step), (Finger::Moves, way[1]), "{from} {by}");
        assert_eq!(of(*up), (Finger::Up, way[2]), "{from} {by}");
    }
}

/// The longest step on the screen of the tests, a phone's, in its pixels.
const STEP: f64 = PHONE_STEP * 200.0;

/// How far down the finger was after each move, but for those by a hair, and when each was.
fn steps(test: &mut Test, now: Instant, until: Instant) -> Vec<(Duration, f64)> {
    let mut steps = Vec::new();
    let mut at: Option<f64> = None;
    while let Some(due) = test.touch.wakes().filter(|due| *due <= until) {
        test.sent.clear();
        test.touch.rests(due, &mut |sent| test.sent.push(sent));
        for sent in &test.sent {
            let down = f64::from(sent.at.y) / f64::from(u16::MAX) * 400.0;
            if sent.finger == Finger::Moves && at.is_none_or(|at| (down - at).abs() >= 1.0) {
                steps.push((due - now, down));
                at = Some(down);
            }
        }
    }
    steps
}

#[test]
fn a_very_long_turn_goes_in_steps_each_16_ms_and_none_longer_than_the_longest() {
    for by in [150.0, -150.0] {
        let (mut test, now) = (Test::default(), Instant::now());
        test.wheel(1, MIDDLE, by, now);
        let steps = steps(&mut test, now, now + REST * 5);
        // Two of 7.2 pixels, and the 135.6 that are left are five.
        assert_eq!(steps.len(), 7, "{steps:?}");
        let mut at = 200.0;
        for (nth, (when, down)) in steps.iter().enumerate() {
            assert_eq!(*when, STIRS * (u32::try_from(nth).unwrap() + 1));
            let step = (down - at) * by.signum();
            let longest = if nth < 2 { 7.2 } else { STEP };
            assert!(step > 0.0 && step <= longest + 0.02, "{nth}: {step}");
            at = *down;
        }
        assert!((at - 200.0 - by).abs() < 0.02, "{at}");
        // It rests after its last step, not after the turn.
        assert!(test.touch.wakes().is_none());
        assert_eq!(test.went(), [(1, Finger::Up, (200.0 + by) as u32)]);
    }
}

#[test]
fn a_turn_no_longer_than_a_step_goes_in_one_move_as_does_the_rest_after_the_first_two() {
    let (mut test, now) = (Test::default(), Instant::now());
    // After the first two, just as much as one step is left; then a turn of one step.
    test.wheel(1, MIDDLE, 14.4 + STEP - 0.1, now);
    test.rest(now + STIRS * 3);
    let way = [
        (1, Finger::Down, 200),
        (1, Finger::Moves, 207),
        (1, Finger::Moves, 214),
        (1, Finger::Moves, 242),
    ];
    assert_eq!(test.went(), way);
    test.wheel(1, MIDDLE, STEP - 0.1, now + STIRS * 3);
    assert_eq!(test.went(), [(1, Finger::Moves, 269)]);
    // Back within what one step holds: at once too.
    test.wheel(1, MIDDLE, 0.0 - STEP + 0.1, now + STIRS * 4);
    assert_eq!(test.went(), [(1, Finger::Moves, 242)]);
}

#[test]
fn a_late_step_makes_the_way_slower_and_no_step_longer() {
    let (mut test, now) = (Test::default(), Instant::now());
    test.wheel(1, MIDDLE, 100.0, now);
    test.went();
    let (mut at, mut late) = (200.0, now);
    for _ in 0..5 {
        late += REST * 3;
        test.touch.rests(late, &mut |sent| test.sent.push(sent));
        let sent = test.sent.pop().unwrap();
        assert!(test.sent.is_empty(), "one step a time");
        let down = f64::from(sent.at.y) / f64::from(u16::MAX) * 400.0;
        assert!(down > at && down - at <= STEP + 0.02);
        at = down;
    }
}

#[test]
fn turns_while_steps_are_left_lengthen_the_way_and_one_back_ends_what_is_left_at_once() {
    let (mut test, now) = (Test::default(), Instant::now());
    test.wheel(1, MIDDLE, 100.0, now);
    test.wheel(1, MIDDLE, 50.0, now + STIRS / 2);
    let forth = steps(&mut test, now, now + STIRS * 8);
    assert!((forth.last().unwrap().1 - 350.0).abs() < 0.02, "{forth:?}");

    // Three steps of a long way are done. The turn back begins where the finger is.
    let now = now + REST * 5;
    test.rest(now);
    test.went();
    test.wheel(1, MIDDLE, 150.0, now);
    test.rest(now + STIRS * 3);
    let at = test.went().last().unwrap().2;
    assert!((240..=243).contains(&at), "{at}");
    let back = now + STIRS * 3 + STIRS / 2;
    test.wheel(1, MIDDLE, -20.0, back);
    assert!(test.went().is_empty(), "a step a 16 ms, also back");
    test.rest(now + STIRS * 4);
    assert_eq!(test.went(), [(1, Finger::Moves, at - 20)]);
    test.rest(now + REST * 5);
    assert_eq!(test.went().last(), Some(&(1, Finger::Up, at - 20)));
}

#[test]
fn a_turn_back_on_the_way_to_the_edge_is_not_kept_for_the_next_finger() {
    let (mut test, now) = (Test::default(), Instant::now());
    test.wheel(1, MIDDLE, 5000.0, now);
    test.rest(now + STIRS * 3);
    let at = test.went().last().unwrap().2;
    test.wheel(1, MIDDLE, -20.0, now + STIRS * 3);
    test.rest(now + REST * 5);
    let went = test.went();
    assert_eq!(went.first(), Some(&(1, Finger::Moves, at - 20)));
    assert_eq!(went.last(), Some(&(1, Finger::Up, at - 20)));
}

#[test]
fn the_longest_step_is_at_most_60_points_on_each_phone_and_tablet() {
    // The short sides in points, of the narrowest and the widest of each.
    for (part, sides) in [(PHONE_STEP, [320.0, 440.0]), (TABLET_STEP, [744.0, 1032.0])] {
        for side in sides {
            assert!((40.0..=60.0).contains(&(part * side)), "{side}");
        }
    }
    // A tablet's screen, 3 by 4, has the shorter part.
    let (mut test, now) = (Test::default(), Instant::now());
    let shape = Target {
        shape: (450, 600),
        ..target(1)
    };
    let frame = DeviceFrame {
        screen: [0, 0, 300, 400],
    };
    let send = &mut |sent: Sent| test.sent.push(sent);
    (test.touch).wheels(shape, (frame, (150.0, 200.0)), (0.0, 100.0), now, send);
    let steps = steps(&mut test, now, now + REST);
    let longest = steps.windows(2).map(|two| two[1].1 - two[0].1);
    assert!(longest.fold(0.0, f64::max) <= TABLET_STEP * 300.0 + 0.02);
}

#[test]
fn a_finger_lifted_before_the_rest_of_its_way_never_taps_and_the_rest_never_goes() {
    let (mut test, now) = (Test::default(), Instant::now());
    test.wheel(1, MIDDLE, 60.0, now);
    // Even before its first step it is no tap: it makes that step and comes up there.
    test.lift();
    let way = [
        (1, Finger::Down, 200),
        (1, Finger::Moves, 207),
        (1, Finger::Up, 207),
    ];
    assert_eq!(test.went(), way);
    assert!(test.rest(now + REST * 5).is_empty());
    // Nor does a finger after it get any of that.
    test.press(MIDDLE);
    assert!(test.rest(now + REST * 5).is_empty());
    assert_eq!(test.went(), [(1, Finger::Down, 200)]);
}

#[test]
fn a_finger_that_dragged_stirs_while_it_rests_and_ends_in_its_place() {
    let (mut test, now) = (Test::default(), Instant::now());
    test.press(MIDDLE);
    // One that did not drag is still: it may be a tap or a long press.
    assert!(test.touch.wakes().is_none());
    for step in 1..=3 {
        test.drag(
            (200.0, 250.0 + f64::from(step) * 40.0),
            now + STIRS * step / 2,
        );
    }
    let last = now + STIRS * 3 / 2;
    assert_eq!(test.sent.len(), 4, "in motion it does not stir");
    test.sent.clear();
    let dues = test.rest(last + Duration::from_secs(5));
    assert_eq!(dues.first(), Some(&(last + STIRS)));
    let end = *dues.last().unwrap();
    assert!((last + REST..last + REST + STIRS * 2).contains(&end));
    let place = point(FRAME, (200.0, 370.0));
    for (at, sent) in test.sent.iter().enumerate() {
        let off = if at % 2 == 0 { HAIR } else { 0 };
        let there = (sent.at.x - place.x, sent.at.y - place.y);
        assert_eq!((sent.finger, there), (Finger::Moves, (off, off)));
    }
    assert_eq!(test.sent.last().unwrap().at, place);
    assert!(test.touch.wakes().is_none(), "then it is still");
    // It comes up in its place also in the middle of it, and at the screen's corners.
    for (far, corner, off) in [(9000.0, u16::MAX, u16::MAX - HAIR), (-9000.0, 0, HAIR)] {
        let mut test = Test::default();
        test.press(MIDDLE);
        test.sent.clear();
        test.drag((far, far), last);
        test.rest(last + STIRS);
        test.lift();
        let at: Vec<Point> = test.sent.iter().map(|sent| sent.at).collect();
        assert_eq!(at, [corner, off, corner].map(|at| Point { x: at, y: at }));
    }
}

#[test]
fn a_finger_that_rests_on_an_android_device_is_still() {
    let (mut test, now) = (Test::default(), Instant::now());
    let emulator = DeviceId::Emulator(AvdId::parse("Pixel_9").unwrap());
    let on = Target {
        id: emulator,
        ..target(1)
    };
    let sent = &mut test.sent;
    test.touch
        .presses(on, point(FRAME, MIDDLE), &mut |one| sent.push(one));
    test.drag((200.0, 330.0), now);
    assert_eq!(test.sent.len(), 2);
    assert!(test.touch.wakes().is_none());
    assert!(test.rest(now + REST * 5).is_empty());
    assert_eq!(test.sent.len(), 2, "it was moved by a hair");
}

#[test]
fn the_wheel_does_nothing_beside_the_screen_or_while_the_button_is_down() {
    let (mut test, now) = (Test::default(), Instant::now());
    test.wheel(1, (50.0, 250.0), 100.0, now);
    test.wheel(1, MIDDLE, f64::NAN, now);
    assert!(test.went().is_empty());
    test.press(MIDDLE);
    test.wheel(1, MIDDLE, 100.0, now);
    assert_eq!(test.went(), [(1, Finger::Down, 200)]);
    assert!(test.touch.wakes().is_none());
}

#[test]
fn a_press_and_another_device_end_the_wheels_finger() {
    let (mut test, now) = (Test::default(), Instant::now());
    test.wheel(1, MIDDLE, 20.0, now);
    test.wheel(2, MIDDLE, 20.0, now);
    test.press(MIDDLE);
    let way = [
        (1, Finger::Down, 200),
        (1, Finger::Moves, 207),
        (1, Finger::Up, 207),
        (2, Finger::Down, 200),
        (2, Finger::Moves, 207),
        (2, Finger::Up, 207),
        (1, Finger::Down, 200),
    ];
    assert_eq!(test.went(), way);
}
