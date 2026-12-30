//! Whether a touch went on to the device (ADR 0357, step 8).
//!
//! Must not depend on: the real helper.

use std::sync::Mutex;
use std::sync::mpsc::channel;

use super::{PATIENCE, TIMES, fakes, small, version};
use crate::client::{Handed, State};
use crate::message::{Asked, Button, Finger, Point, Told};

const AT: Point = Point { x: 1, y: 2 };

#[test]
fn a_question_goes_behind_the_touch_and_waits_for_its_own_answer() {
    let (go, wait) = channel::<(u32, bool)>();
    let (say, asked) = channel();
    let wait = Mutex::new(wait);
    let mut fakes = fakes(TIMES, move |_, mut helper| {
        helper.hello();
        helper.size(small());
        helper.tell(&Told::Hands(true));
        helper.frame(0, 1);
        while let Ok((number, on)) = wait.lock().unwrap().recv() {
            helper.tell(&Told::Handed { number, on });
        }
        let _ = say.send(helper.ended());
    });
    let live = fakes.live();
    fakes.until(&live, |live| {
        version(live) == 1 && live.hands() == Some(true)
    });
    assert!(live.touch(Finger::Up, AT));
    let first = live.ask_handed().unwrap();
    assert_eq!(live.handed(first), Handed::Waits);
    assert!(live.press(Button::Home));
    let second = live.ask_handed().unwrap();
    // The answer to the first is none to the second.
    go.send((first, true)).unwrap();
    go.send((second, false)).unwrap();
    fakes.until(&live, |live| live.handed(second) != Handed::Waits);
    assert_eq!(live.handed(second), Handed::Unknown, "it was dropped");
    assert_eq!(live.handed(first), Handed::Unknown, "it is over");
    let third = live.ask_handed().unwrap();
    go.send((third, true)).unwrap();
    fakes.until(&live, |live| live.handed(third) == Handed::On);
    drop((go, live));
    let up = Finger::Up;
    assert_eq!(
        asked.recv_timeout(PATIENCE).unwrap(),
        [
            Asked::Touch { finger: up, at: AT },
            Asked::Handed { number: 1 },
            Asked::Press(Button::Home),
            Asked::Handed { number: 2 },
            Asked::Handed { number: 3 },
        ]
    );
}

#[test]
fn with_the_helper_that_ended_before_its_answer_it_is_not_known() {
    let (go, wait) = channel::<()>();
    let wait = Mutex::new(wait);
    let mut fakes = fakes(TIMES, move |start, mut helper| {
        helper.hello();
        helper.size(small());
        helper.tell(&Told::Hands(true));
        helper.frame(0, 1);
        if start == 0 {
            wait.lock().unwrap().recv().unwrap();
            return;
        }
        helper.ended();
    });
    let live = fakes.live();
    fakes.until(&live, |live| {
        version(live) == 1 && live.hands() == Some(true)
    });
    assert!(live.touch(Finger::Up, AT));
    let asked = live.ask_handed().unwrap();
    assert_eq!(live.handed(asked), Handed::Waits);
    go.send(()).unwrap();
    fakes.until(&live, |live| version(live) == 2);
    assert_eq!(live.state(), State::Live, "another helper is there");
    assert_eq!(live.handed(asked), Handed::Unknown);
}

#[test]
fn a_second_answer_to_one_question_changes_nothing() {
    let mut fakes = fakes(TIMES, move |_, mut helper| {
        helper.hello();
        helper.size(small());
        helper.tell(&Told::Hands(true));
        helper.frame(0, 1);
        let (asked, _) = helper.channel.asked().unwrap();
        assert_eq!(asked, Asked::Handed { number: 1 });
        for on in [false, true] {
            helper.tell(&Told::Handed { number: 1, on });
        }
        // It says that both were read.
        helper.frame(0, 2);
        helper.ended();
    });
    let live = fakes.live();
    fakes.until(&live, |live| {
        version(live) == 1 && live.hands() == Some(true)
    });
    let asked = live.ask_handed().unwrap();
    fakes.until(&live, |live| version(live) == 2);
    assert_eq!(live.handed(asked), Handed::Unknown);
    fakes.over(live);
}
