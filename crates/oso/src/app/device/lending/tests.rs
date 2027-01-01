//! Tests of the loans of devices: which end, and what the question says.
//!
//! Must not depend on: the app, a thread or a program; the question and each end are the flows'.

use std::time::{Duration, Instant};

use oso_core::buffer::BufferId;
use oso_core::editor::{DeviceLent, Editor};

use super::super::shown::Shown;
use super::super::which::{DeviceId, Udid};
use super::{Asked, Devices, Lending, Loan, State, question};
use crate::app::input::{DEAF, drops};
use crate::channel::Connection;
use crate::channel::picture::Pace;

fn agent(number: u64) -> Connection {
    Connection { run: 1, number }
}

fn loan(buffer: BufferId, number: u64) -> Loan {
    Loan {
        buffer,
        device: format!("iPhone {number}"),
        agent: format!("session {number}"),
        connection: agent(number),
        looks: Pace::default(),
        lent: DeviceLent::Look,
        acts: Pace::default(),
        kept: None,
        elsewhere: None,
    }
}

#[test]
fn a_loan_ends_with_its_buffer_or_when_its_device_is_off_or_gone_and_not_before() {
    let mut editor = Editor::default();
    let mut devices = Devices::default();
    let states = [
        (State::On(None), None),
        (State::Booting(Instant::now()), None),
        (State::Off, Some("the device is off")),
        (State::Gone, Some("the device is gone")),
    ];
    let mut wanted = Vec::new();
    for (number, (state, why)) in (0_u64..).zip(states) {
        let buffer = editor.add_device(format!("*device: {number}*"), "iPhone");
        let id = DeviceId::Simulator(
            Udid::parse(&format!("0A1B2C3D-0000-4000-8000-00000000000{number}")).unwrap(),
        );
        let mut shown = Shown::new((id, "iPhone".into(), "iOS 26.5".into()), buffer);
        shown.state = state;
        devices.shown.push(shown);
        devices.lending.loans.push(loan(buffer, number));
        wanted.extend(why.map(|why| (buffer, why)));
    }
    let killed = editor.window().buffer();
    devices.lending.loans.push(loan(killed, 9));
    wanted.push((killed, "its buffer was killed"));
    assert_eq!(devices.ended_loans(), wanted);
}

#[test]
fn a_loan_is_found_by_its_device_and_by_its_agent_alone() {
    let mut editor = Editor::default();
    let (one, other) = (editor.add_device("*a*", "a"), editor.add_device("*b*", "b"));
    let lending = Lending {
        loans: vec![loan(one, 1)],
        asked: None,
    };
    assert!(lending.of_buffer(one).is_some());
    assert!(lending.of_buffer(other).is_none());
    assert_eq!(lending.lent_to(agent(1)), Some(one));
    // Another run of the channel numbers its connections anew.
    let another = Connection { run: 2, number: 1 };
    assert_eq!(
        (lending.lent_to(agent(2)), lending.lent_to(another)),
        (None, None)
    );
}

#[test]
fn only_an_open_question_has_a_prompt_whose_keys_may_be_dropped() {
    let mut editor = Editor::default();
    let buffer = editor.add_device("*a*", "a");
    let mut lending = Lending::default();
    assert!(lending.question().is_none());
    let rows = Vec::new();
    lending.asked = Some(Asked::Whom { buffer, rows });
    assert!(lending.question().is_none());
    let (prompt, at) = (editor.ask("Really?", "ignore").unwrap(), Instant::now());
    lending.asked = Some(Asked::Whether {
        loan: Box::new(loan(buffer, 1)),
        prompt,
        at,
    });
    assert_eq!(lending.question(), Some((prompt, at)));
    assert_eq!(DEAF, Duration::from_millis(500));
    for (after, repeat, dropped) in [
        (Duration::ZERO, false, true),
        (DEAF.saturating_sub(Duration::from_millis(1)), false, true),
        (DEAF, false, false),
        (DEAF, true, true),
    ] {
        assert_eq!(drops(at, at + after, repeat), dropped, "{after:?} {repeat}");
    }
}

/// The author's words (2026-12-30).
#[test]
fn the_question_names_the_device_and_the_agent_and_says_what_it_sees() {
    assert_eq!(
        question(("iPhone 17", "iOS 26.5"), false, "session fix-login"),
        "Lend iPhone 17 (iOS 26.5) to session fix-login? Until you end it, it sees all the device \
         shows: accounts signed in there and what you type there, also while its window is not \
         shown. With A it also taps and types there as you, in password fields too, while its window \
         is shown, and oso does not ask before each act."
    );
}

/// The author's words (2027-01-01).
#[test]
fn the_question_about_an_android_device_promises_only_what_there_is() {
    assert_eq!(
        question(("Pixel 9", "Android 16"), true, "session fix-login"),
        "Lend Pixel 9 (Android 16) to session fix-login? Until you end it, it sees all the device \
         shows: accounts signed in there and what you type there, also while its window is not \
         shown. With A it also presses Home, Back and Recents and scrolls there as you, while its \
         window is shown, and oso does not ask before each act."
    );
}
