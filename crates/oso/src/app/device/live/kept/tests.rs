//! Tests of a look that the helper keeps for an act, with a made-up helper.
//!
//! Must not depend on: a helper's process, or a loan.

use std::sync::Arc;
use std::time::Duration;

use oso_device::client::{Handed, Look, Names, State, Things, Typing};
use oso_device::message::{Finger, TextOver, Typed};

use super::super::tests::{ASKED, MadeUp, Test, phone};
use super::super::{Came, Order};
use super::{Ask, Does, Text};
use crate::channel::protocol::device::What;

const LONG: Duration = Duration::from_secs(60);

fn seen() -> Names {
    Names::Seen(Arc::new(Things {
        all: Vec::new(),
        whole: true,
        moved: false,
    }))
}

fn looks_at(test: &Test, keep: bool) -> Option<u32> {
    test.is(State::Live, Some(1));
    test.picture.1.lock().unwrap().looks.says(seen());
    let ask = super::super::Ask {
        udid: phone(),
        number: 1,
        what: What::Elements,
        keep,
    };
    test.orders.send(Order::LookAt(ask)).unwrap();
    test.saw.recv_timeout(LONG).unwrap().1.unwrap().kept
}

fn left(picture: &MadeUp) -> Vec<u32> {
    picture.1.lock().unwrap().looks.left.clone()
}

fn still(test: &Test, look: u32, run: u64) {
    let ask = Ask {
        udid: phone(),
        run,
        look,
        does: Does::Look { number: 7, at: 3 },
    };
    test.orders.send(Order::Kept(ask)).unwrap();
}

/// What comes of the question about a thing, past the frames that come.
fn came(test: &Test) -> (u64, Option<bool>) {
    loop {
        if let (_, Came::Still(number, there)) = test.told.recv_timeout(LONG).unwrap() {
            return (number, there);
        }
    }
}

#[test]
fn a_look_is_left_unless_it_is_kept() {
    let test = Test::new();
    assert_eq!(looks_at(&test, false), None);
    assert_eq!(left(&test.picture), [1]);
    let test = Test::new();
    assert_eq!(looks_at(&test, true), Some(1));
    assert!(left(&test.picture).is_empty());
}

#[test]
fn whether_a_thing_is_there_is_told_once_the_helper_says() {
    for there in [Some(true), Some(false), None] {
        let test = Test::new();
        let look = looks_at(&test, true).unwrap();
        still(&test, look, 1);
        // The helper looks, and then says.
        while test.picture.1.lock().unwrap().looks.still.is_none() {
            std::thread::yield_now();
        }
        test.picture.1.lock().unwrap().looks.still = Some((3, Look::Looked(there)));
        test.orders.send(Order::Look).unwrap();
        assert_eq!(came(&test), (7, there));
    }
}

#[test]
fn a_look_that_was_left_or_is_another_s_answers_for_no_thing() {
    let test = Test::new();
    let look = looks_at(&test, true).unwrap();
    still(&test, look + 1, 1);
    assert_eq!(came(&test), (7, None), "no such look");
    let leave = Ask {
        udid: phone(),
        run: 1,
        look,
        does: Does::Leave,
    };
    test.orders.send(Order::Kept(leave)).unwrap();
    still(&test, look, 1);
    assert_eq!(came(&test), (7, None));
    assert_eq!(left(&test.picture), [look]);
}

fn asks(test: &Test, look: u32, does: Does) {
    let (udid, run) = (phone(), 1);
    let ask = Ask {
        udid,
        run,
        look,
        does,
    };
    test.orders.send(Order::Kept(ask)).unwrap();
}

fn types(test: &Test, look: u32) {
    let key = Typed::new(4, 0).unwrap();
    let text = Text(vec![key; 3]);
    let (number, at) = (7, 2);
    asks(test, look, Does::Type { number, at, text });
}

fn typed(test: &Test) -> (u64, TextOver) {
    loop {
        if let (_, Came::Typed(number, how)) = test.told.recv_timeout(LONG).unwrap() {
            return (number, how);
        }
    }
}

#[test]
fn how_a_text_ended_is_told_once_the_helper_says() {
    let test = Test::new();
    let look = looks_at(&test, true).unwrap();
    types(&test, look);
    while test.picture.1.lock().unwrap().looks.typing.is_none() {
        std::thread::yield_now();
    }
    let its = test.picture.1.lock().unwrap().looks.typing;
    assert_eq!(its, Some((2, 3, Typing::Types)));
    asks(&test, look, Does::Stop { person: true });
    let over = Typing::Over(TextOver::Partly);
    test.picture.1.lock().unwrap().looks.typing = Some((2, 3, over));
    test.orders.send(Order::Look).unwrap();
    assert_eq!(typed(&test), (7, TextOver::Partly));
    asks(&test, look, Does::Leave);
    while left(&test.picture).is_empty() {
        std::thread::yield_now();
    }
    assert_eq!(test.picture.1.lock().unwrap().looks.stops, [true]);
}

#[test]
fn a_text_for_no_look_is_not_typed_and_one_whose_helper_went_is_not_whole() {
    let test = Test::new();
    let look = looks_at(&test, true).unwrap();
    types(&test, look + 1);
    assert_eq!(typed(&test), (7, TextOver::NoFocus));
    types(&test, look);
    while (test.picture.1.lock().unwrap().looks.typing.take()).is_none() {
        std::thread::yield_now();
    }
    test.orders.send(Order::Look).unwrap();
    assert_eq!(typed(&test), (7, TextOver::Partly));
}

/// What is told of the act of this number, past the frames that come.
fn handed(test: &Test) -> (u64, bool) {
    loop {
        if let (_, Came::Handed(number, on)) = test.told.recv_timeout(LONG).unwrap() {
            return (number, on);
        }
    }
}

#[test]
fn whether_a_touch_went_on_is_asked_behind_it_and_told_once_the_helper_says() {
    for (how, on) in [(Handed::On, true), (Handed::Unknown, false)] {
        let test = Test::new();
        test.is(State::Live, Some(1));
        test.picture.1.lock().unwrap().handed = Some(Handed::Waits);
        test.touch(1, Finger::Down, 3);
        test.touch(1, Finger::Moves, 4);
        test.touch(1, Finger::Up, 4);
        test.orders.send(Order::Handed(phone(), 1, 7)).unwrap();
        // It looks once more with no answer there.
        test.orders.send(Order::Look).unwrap();
        while !test.picture.got().contains(&ASKED) {
            std::thread::yield_now();
        }
        test.picture.1.lock().unwrap().handed = Some(how);
        test.orders.send(Order::Look).unwrap();
        assert_eq!(handed(&test), (7, on));
        let got = test.picture.got();
        let up = (Some(Finger::Up), 4);
        assert_eq!(got[got.len() - 2..], [up, ASKED], "{got:?}");
    }
}

#[test]
fn with_no_helper_to_ask_it_is_not_known_whether_a_touch_went_on() {
    let test = Test::new();
    test.orders.send(Order::Handed(phone(), 1, 7)).unwrap();
    assert_eq!(handed(&test), (7, false));
    // Nor is anything told of a picture that shows no more.
    test.orders.send(Order::Handed(phone(), 2, 8)).unwrap();
    assert_eq!(test.got(), [ASKED]);
}

#[test]
fn a_text_is_not_printed() {
    let text = Text(vec![Typed::new(4, 0).unwrap()]);
    let (number, at) = (7, 2);
    let printed = format!("{:?}", Does::Type { number, at, text });
    assert_eq!(printed, "Type { number: 7, at: 2, text: Text(..) }");
}
