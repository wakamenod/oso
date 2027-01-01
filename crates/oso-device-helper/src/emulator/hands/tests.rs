//! Tests of what a finger and the buttons say to a stand-in for curl, and of the end of a call.
//!
//! Must not depend on: an emulator, or the real curl, which `tests/emulator.rs` has.

use oso_device::message::{CONTROL, SHIFT};
use oso_platform::process::{Carried, Signal, start_time};

use super::super::tests::{StandIn, found, until};
use super::super::wire::tests::shot;
use super::*;

const MIDDLE: Point = Point {
    x: u16::MAX / 2,
    y: u16::MAX / 2,
};
const CORNER: Point = Point {
    x: u16::MAX,
    y: u16::MAX,
};

/// A stand-in whose screen is of 1080 x 2400 pixels, and that takes what is said.
fn takes(name: &str) -> StandIn {
    let curl = StandIn::new(name, "cat \"$at/answer\"; printf 0 >&2");
    curl.answers(&[&shot(1080, 2400)]);
    curl
}

fn hands(curl: &StandIn) -> Hands {
    Hands::new(found(), curl.curls(), Arc::new(|| {})).unwrap()
}

/// What a call hears of these messages.
fn said(messages: &[Vec<u8>]) -> Vec<u8> {
    messages
        .iter()
        .flat_map(|message| framed(message))
        .collect()
}

#[test]
fn all_goes_through_one_call_in_order_and_the_finger_comes_up_as_it_goes() {
    let curl = takes("order");
    let hands = hands(&curl);
    until("hands", || hands.takes() == Some(true));
    let config = curl.read("config");
    assert!(config.contains("/streamInputEvent\""), "{config}");
    // No finger is down: these say nothing.
    hands.touch(Finger::Moves, MIDDLE, None);
    hands.touch(Finger::Up, MIDDLE, None);
    hands.touch(Finger::Down, MIDDLE, None);
    hands.press(Button::Back);
    hands.touch(Finger::Moves, CORNER, None);
    drop(hands);
    let wanted = said(&[
        wire::finger((0, 0), false),
        wire::finger((539, 1199), true),
        wire::pressed("GoBack"),
        wire::finger((1079, 2399), true),
        wire::finger((1079, 2399), false),
    ]);
    assert_eq!(curl.bytes("asked"), wanted);
    curl.until_running(0);
}

#[test]
fn each_button_has_its_name() {
    let curl = takes("buttons");
    let hands = hands(&curl);
    until("hands", || hands.takes() == Some(true));
    for button in Button::ALL {
        hands.press(button);
    }
    drop(hands);
    let names = ["GoHome", "Power", "GoBack", "AppSwitch"].map(wire::pressed);
    let wanted = [&[wire::finger((0, 0), false)][..], &names].concat();
    assert_eq!(curl.bytes("asked"), said(&wanted));
}

#[test]
fn keys_go_behind_the_finger_in_their_order() {
    let curl = takes("keys");
    let hands = hands(&curl);
    until("hands", || hands.takes() == Some(true));
    let keys = [(4, 0), (25, CONTROL), (53, SHIFT)];
    let keys = keys.map(|(code, held)| Typed::new(code, held).unwrap());
    hands.touch(Finger::Down, MIDDLE, None);
    hands.touch(Finger::Up, MIDDLE, None);
    for key in keys {
        hands.key(key);
    }
    drop(hands);
    let finger = [(0, 0), (539, 1199), (539, 1199)]
        .into_iter()
        .zip([false, true, false])
        .map(|(at, down)| wire::finger(at, down));
    let wanted: Vec<Vec<u8>> = finger
        .chain(keys.into_iter().flat_map(wire::typed))
        .collect();
    assert_eq!(curl.bytes("asked"), said(&wanted));
}

#[test]
fn keys_that_come_at_once_go_one_by_one_and_none_is_lost() {
    let curl = takes("burst");
    let hands = hands(&curl);
    until("hands", || hands.takes() == Some(true));
    let keys: Vec<Typed> = (4..14).map(|code| Typed::new(code, 0).unwrap()).collect();
    let began = Instant::now();
    for key in &keys {
        hands.key(*key);
    }
    drop(hands);
    assert!(began.elapsed() >= KEY_PAUSE * 9, "{:?}", began.elapsed());
    let lifted = [wire::finger((0, 0), false)];
    let wanted: Vec<Vec<u8>> = lifted
        .into_iter()
        .chain(keys.into_iter().flat_map(wire::typed))
        .collect();
    assert_eq!(curl.bytes("asked"), said(&wanted));
}

#[test]
fn a_key_that_comes_after_a_pause_goes_at_once() {
    let now = Instant::now();
    assert_eq!(still_to_wait(None, now), Duration::ZERO, "the first");
    assert_eq!(still_to_wait(Some(now), now), KEY_PAUSE);
    let later = |part: u32| still_to_wait(Some(now), now + KEY_PAUSE * part / 4);
    assert_eq!(later(1), KEY_PAUSE * 3 / 4);
    assert_eq!(later(4), Duration::ZERO);
    assert_eq!(later(400), Duration::ZERO);
}

#[test]
fn after_a_lost_call_the_next_lifts_the_finger_where_it_was_and_it_stays_out() {
    let curl = takes("lost");
    let hands = hands(&curl);
    until("hands", || hands.takes() == Some(true));
    hands.touch(Finger::Down, CORNER, None);
    hands.touch(Finger::Moves, MIDDLE, None);
    let whole = said(&[
        wire::finger((0, 0), false),
        wire::finger((1079, 2399), true),
        wire::finger((539, 1199), true),
    ]);
    let running = curl.until_heard(&whole);
    let started = start_time(running).unwrap().unwrap();
    Carried::new(running, started).signal(Signal::Kill).unwrap();
    until("its loss", || hands.takes() == Some(false));
    hands.touch(Finger::Moves, CORNER, None);
    until("hands again", || hands.takes() == Some(true));
    hands.touch(Finger::Moves, CORNER, None);
    hands.press(Button::Home);
    drop(hands);
    let wanted = said(&[wire::finger((539, 1199), false), wire::pressed("GoHome")]);
    assert_eq!(curl.bytes("asked"), wanted);
}

/// Asks whether the last one went on; the answer comes later.
fn asks(hands: &Hands) -> Receiver<bool> {
    let (say, said) = channel();
    hands.went(Box::new(move |went| {
        let _ = say.send(went);
    }));
    said
}

const ANSWERS: Duration = Duration::from_secs(5);

#[test]
fn a_press_went_on_if_its_call_took_it_and_goes_on() {
    let curl = takes("went");
    let hands = hands(&curl);
    until("hands", || hands.takes() == Some(true));
    assert_eq!(asks(&hands).recv_timeout(ANSWERS), Ok(false), "nothing yet");
    hands.press(Button::Back);
    let asked = Instant::now();
    assert_eq!(asks(&hands).recv_timeout(ANSWERS), Ok(true));
    assert!(asked.elapsed() >= LASTS, "it was seen to go on");
    hands.touch(Finger::Down, MIDDLE, None);
    assert_eq!(asks(&hands).recv_timeout(ANSWERS), Ok(false), "it is down");
    hands.touch(Finger::Up, MIDDLE, None);
    assert_eq!(asks(&hands).recv_timeout(ANSWERS), Ok(true));
    // Whoever still waits as it goes is told no.
    hands.press(Button::Home);
    let waits = asks(&hands);
    drop(hands);
    assert_eq!(waits.recv_timeout(ANSWERS), Ok(false));
}

#[test]
fn a_press_whose_call_ends_or_that_came_with_none_did_not_go_on() {
    let curl = takes("went-lost");
    let hands = hands(&curl);
    until("hands", || hands.takes() == Some(true));
    hands.press(Button::Home);
    let whole = said(&[wire::finger((0, 0), false), wire::pressed("GoHome")]);
    let running = curl.until_heard(&whole);
    let started = start_time(running).unwrap().unwrap();
    Carried::new(running, started).signal(Signal::Kill).unwrap();
    assert_eq!(
        asks(&hands).recv_timeout(ANSWERS),
        Ok(false),
        "its call ended"
    );
    until("its loss", || hands.takes() == Some(false));
    hands.press(Button::Home);
    assert_eq!(asks(&hands).recv_timeout(ANSWERS), Ok(false), "no call");
    until("hands again", || hands.takes() == Some(true));
    // The new call never had it.
    assert_eq!(asks(&hands).recv_timeout(ANSWERS), Ok(false));
}

#[test]
fn nobody_is_touched_where_another_program_listens() {
    let curl = takes("elsewhere");
    curl.listens("[::1]:8554");
    let hands = hands(&curl);
    until("an answer", || hands.takes() == Some(false));
    hands.touch(Finger::Down, MIDDLE, None);
    drop(hands);
    assert!(!curl.has("config"), "curl was started");
}

#[test]
fn a_screen_that_is_off_takes_no_touch() {
    let curl = takes("dark");
    curl.answers(&[&[]]);
    let hands = hands(&curl);
    until("an answer", || hands.takes() == Some(false));
    curl.answers(&[&shot(800, 1280)]);
    until("hands", || hands.takes() == Some(true));
}

#[test]
fn while_many_wait_only_moves_are_left_out() {
    let ((to, from), (_goes, gone)) = (channel(), channel());
    let hands = Hands {
        to,
        waiting: Arc::default(),
        takes: Arc::default(),
        gone,
    };
    for _ in 0..1000 {
        hands.touch(Finger::Moves, MIDDLE, None);
    }
    hands.touch(Finger::Up, MIDDLE, None);
    hands.press(Button::Home);
    let came: Vec<What> = from.try_iter().collect();
    assert_eq!(came.len(), MOST_WAIT + 2);
    let [.., What::Finger(Finger::Up, ..), What::Press(Button::Home)] = came[..] else {
        panic!("the last two")
    };
}

/// What a picture of a closed device has that shows this `part`, and what its emulator says of its whole screen.
fn closed(part: Part, whole: (u32, u32)) -> Vec<u8> {
    let (width, height) = part.size;
    [
        shot(width, height),
        wire::tests::folded(part),
        wire::tests::hardware(whole),
    ]
    .concat()
}

#[test]
fn a_finger_on_a_folded_device_is_in_the_part_that_shows_and_on_the_whole_screen_once_it_opens() {
    let curl = takes("folded");
    let part = Part {
        at: (100, 40),
        size: (884, 2168),
    };
    // Closed as the hands came: the one picture is of the part.
    curl.answers(&[&closed(part, (1768, 2208))]);
    let hands = hands(&curl);
    until("hands", || hands.takes() == Some(true));
    for part in [Some(part), None] {
        hands.touch(Finger::Down, CORNER, part);
        hands.touch(Finger::Up, CORNER, part);
    }
    curl.until_heard(&said(&[
        wire::finger((0, 0), false),
        wire::finger((983, 2207), true),
        wire::finger((983, 2207), false),
        wire::finger((1767, 2207), true),
        wire::finger((1767, 2207), false),
    ]));
}

/// A trial's: 1094 of the 2092 pixels of the outer screen came to lie at 1244, as the emulator measured them by the
/// 1840 of the inner one.
#[test]
fn a_finger_on_the_outer_screen_of_a_closed_pixel_fold_is_measured_by_the_inner_one() {
    let curl = takes("outer");
    let outer = Part {
        at: (0, 0),
        size: (1080, 2092),
    };
    curl.answers(&[&closed(outer, (2208, 1840))]);
    let hands = hands(&curl);
    until("hands", || hands.takes() == Some(true));
    for at in [CORNER, MIDDLE] {
        hands.touch(Finger::Down, at, Some(outer));
        hands.touch(Finger::Up, at, Some(outer));
    }
    curl.until_heard(&said(&[
        wire::finger((0, 0), false),
        wire::finger((2207, 1839), true),
        wire::finger((2207, 1839), false),
        wire::finger((1103, 919), true),
        wire::finger((1103, 919), false),
    ]));
}

#[test]
fn a_closed_device_whose_whole_screen_is_not_known_takes_no_touch_until_it_is_open() {
    let curl = takes("unknown");
    let outer = Part {
        at: (0, 0),
        size: (1080, 2092),
    };
    let format = wire::tests::folded(outer);
    curl.answers(&[&[shot(1080, 2092), format].concat()]);
    let hands = hands(&curl);
    until("an answer", || hands.takes() == Some(false));
    curl.answers(&[&shot(2208, 1840)]);
    until("hands", || hands.takes() == Some(true));
}
