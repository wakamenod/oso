//! The first key after a tap (ADR 0357, step 5): it waits until a tapped field can take it.
//!
//! Must not depend on: a framework of Apple's.

use std::time::{Duration, Instant};

use oso_device::message::{Asked, Button, Finger, Told};

use super::super::{SETTLES, holds};
use super::{Did, Now, Oso, picture, upright};

/// Longer than any test runs.
const EVER: Duration = Duration::from_secs(3600);
const TAP: [Did; 2] = [Did::Touch(Finger::Down, 1), Did::Touch(Finger::Up, 1)];

impl Oso {
    fn taps(&self) {
        self.touch(Finger::Down, 1);
        self.touch(Finger::Up, 1);
    }

    /// Waits until the device got `count` things.
    fn got(&self, count: usize) {
        let until = Instant::now() + Duration::from_secs(20);
        while self.hands.lock().unwrap().1.len() < count {
            assert!(Instant::now() < until, "fewer than {count}");
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

#[test]
fn keys_right_behind_a_tap_wait_and_all_goes_on_in_its_order() {
    let oso = Oso::new(Now::Nothing);
    oso.takes(true);
    let before = Instant::now();
    oso.taps();
    oso.key(4);
    oso.channel.ask(Asked::Press(Button::Home)).unwrap();
    oso.key(5);
    oso.got(3);
    assert!(before.elapsed() >= SETTLES);
    let rest = [Did::Key(4), Did::Press(Button::Home), Did::Key(5)];
    let did: Vec<_> = TAP.into_iter().chain(rest).collect();
    assert_eq!(oso.did(5), did);
}

#[test]
fn a_key_is_held_only_so_long_after_the_finger_came_up() {
    let up = Instant::now();
    let held = |after: Duration| holds(Some(up), up + after, SETTLES);
    assert!(held(Duration::ZERO) && held(SETTLES - Duration::from_millis(1)));
    assert!(!held(SETTLES) && !held(Duration::from_secs(9)));
    assert!(!holds(None, up, SETTLES), "no finger was there");

    // A button right behind a tap waits for nothing.
    let oso = Oso::settling(Now::Nothing, EVER);
    oso.takes(true);
    oso.taps();
    oso.channel.ask(Asked::Press(Button::Home)).unwrap();
    let did: Vec<_> = TAP.into_iter().chain([Did::Press(Button::Home)]).collect();
    assert_eq!(oso.did(3), did);
}

#[test]
fn pictures_go_on_while_a_key_waits_and_one_taken_back_then_is_dropped() {
    let layout = upright();
    let oso = Oso::settling(picture(layout), EVER);
    assert_eq!(oso.told(), Told::Size(layout));
    let _map = oso.gives(layout);
    assert_eq!(oso.told(), Told::Frame { place: 0 });
    oso.takes(true);
    oso.taps();
    oso.key(4);
    oso.got(2);
    // More than there are places.
    for number in 2..=8 {
        oso.shows(picture(layout), number);
        let Told::Frame { place } = oso.told() else {
            panic!("no picture {number}");
        };
        oso.channel.ask(Asked::Free { place }).unwrap();
    }
    oso.channel.ask(Asked::Forget).unwrap();
    assert_eq!(oso.told(), Told::Typed);
    assert_eq!(oso.did(2), TAP);
}

#[test]
fn a_key_that_waits_holds_no_end_up() {
    let oso = Oso::settling(Now::Nothing, EVER);
    oso.takes(true);
    oso.taps();
    oso.key(4);
    assert_eq!(oso.did(2), TAP);
}
