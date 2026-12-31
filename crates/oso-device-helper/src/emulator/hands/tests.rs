//! Tests of what a finger and the buttons say to a stand-in for curl, and of the end of a call.
//!
//! Must not depend on: an emulator, or the real curl, which `tests/emulator.rs` has.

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
    hands.touch(Finger::Moves, MIDDLE);
    hands.touch(Finger::Up, MIDDLE);
    hands.touch(Finger::Down, MIDDLE);
    hands.press(Button::Back);
    hands.touch(Finger::Moves, CORNER);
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
fn after_a_lost_call_the_next_lifts_the_finger_where_it_was_and_it_stays_out() {
    let curl = takes("lost");
    let hands = hands(&curl);
    until("hands", || hands.takes() == Some(true));
    hands.touch(Finger::Down, CORNER);
    hands.touch(Finger::Moves, MIDDLE);
    let whole = said(&[
        wire::finger((0, 0), false),
        wire::finger((1079, 2399), true),
        wire::finger((539, 1199), true),
    ]);
    let running = curl.until_heard(&whole);
    let started = start_time(running).unwrap().unwrap();
    Carried::new(running, started).signal(Signal::Kill).unwrap();
    until("its loss", || hands.takes() == Some(false));
    hands.touch(Finger::Moves, CORNER);
    until("hands again", || hands.takes() == Some(true));
    hands.touch(Finger::Moves, CORNER);
    hands.press(Button::Home);
    drop(hands);
    let wanted = said(&[wire::finger((539, 1199), false), wire::pressed("GoHome")]);
    assert_eq!(curl.bytes("asked"), wanted);
}

#[test]
fn nobody_is_touched_where_another_program_listens() {
    let curl = takes("elsewhere");
    curl.listens("[::1]:8554");
    let hands = hands(&curl);
    until("an answer", || hands.takes() == Some(false));
    hands.touch(Finger::Down, MIDDLE);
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
        hands.touch(Finger::Moves, MIDDLE);
    }
    hands.touch(Finger::Up, MIDDLE);
    hands.press(Button::Home);
    let came: Vec<What> = from.try_iter().collect();
    assert_eq!(came.len(), MOST_WAIT + 2);
    let [.., What::Finger(Finger::Up, _), What::Press(Button::Home)] = came[..] else {
        panic!("the last two")
    };
}
