//! Tests of a key's code on a US keyboard, and of the count of those that wait.
//!
//! Must not depend on: a window or a helper.

use oso_core::key::KeySequence;

use super::super::which::{AvdId, Udid};
use super::*;

fn phone() -> DeviceId {
    DeviceId::Simulator(Udid::parse("0A1B2C3D-0000-4000-8000-00000000000A").unwrap())
}

fn pixel() -> DeviceId {
    DeviceId::Emulator(AvdId::parse("Pixel_9").unwrap())
}

fn key(name: &str) -> KeyPress {
    name.parse::<KeySequence>().unwrap().0[0]
}

/// The code and what is held for the key `name`.
fn of(name: &str) -> Option<(u8, Vec<u8>)> {
    typed(key(name)).map(|typed| (typed.code(), typed.held().collect()))
}

#[test]
fn a_key_is_that_of_a_us_keyboard_with_what_is_held() {
    const CONTROL: u8 = 0xe0;
    const SHIFT: u8 = 0xe1;
    const OPTION: u8 = 0xe2;
    const COMMAND: u8 = 0xe3;
    for (name, code, held) in [
        ("a", 4, vec![]),
        ("z", 29, vec![]),
        ("A", 4, vec![SHIFT]),
        ("1", 30, vec![]),
        ("0", 39, vec![]),
        ("!", 30, vec![SHIFT]),
        (")", 39, vec![SHIFT]),
        ("SPC", 44, vec![]),
        ("-", 45, vec![]),
        ("?", 56, vec![SHIFT]),
        ("RET", 40, vec![]),
        ("ESC", 41, vec![]),
        ("DEL", 42, vec![]),
        ("TAB", 43, vec![]),
        ("<up>", 82, vec![]),
        ("S-<left>", 80, vec![SHIFT]),
        ("<f1>", 58, vec![]),
        ("<f12>", 69, vec![]),
        ("<f13>", 104, vec![]),
        ("C-SPC", 44, vec![CONTROL]),
        ("M-c", 6, vec![COMMAND]),
        ("M-Z", 29, vec![SHIFT, COMMAND]),
        ("s-<right>", 79, vec![OPTION]),
    ] {
        let (is, mut holds) = of(name).unwrap_or_else(|| panic!("{name} has a key"));
        holds.sort_unstable();
        assert_eq!((is, holds), (code, held), "{name}");
    }
    for (id, held) in [(phone(), COMMAND), (pixel(), CONTROL)] {
        let v = paste_key(&id).map(|typed| (typed.code(), typed.held().collect::<Vec<_>>()));
        assert_eq!(v, Some((25, vec![held])));
    }
}

/// Every sign a US keyboard types has a key of its own.
#[test]
fn each_sign_of_ascii_has_one_key_and_other_characters_none() {
    let mut seen = std::collections::HashSet::new();
    for c in ' '..='~' {
        assert!(seen.insert(of_character(c).unwrap()), "{c:?}");
    }
    for c in ['\u{3042}', '\u{e9}', '\u{a5}', '\u{7f}', '\n'] {
        assert_eq!(of_character(c), None, "{c:?}");
    }
}

#[test]
fn an_answer_too_many_or_a_late_one_does_not_break_the_count() {
    let mut keys = Keys::default();
    for _ in 0..3 {
        keys.number();
    }
    assert_eq!(keys.wait(), 3);
    keys.done(2);
    // The same again, and an older one that comes late.
    keys.done(2);
    keys.done(1);
    assert_eq!(keys.wait(), 1);
    // One for a key that was never sent.
    keys.done(9);
    assert_eq!(keys.wait(), 0);
    assert_eq!((keys.number(), keys.wait()), (4, 1), "and none is owed");
}

#[test]
fn keys_dropped_are_waited_for_no_more_and_their_answers_count_for_none_after_them() {
    let mut keys = Keys::default();
    keys.number();
    keys.number();
    keys.behind.push(paste_key(&phone()).unwrap());
    assert_eq!(keys.wait(), 3, "one behind a paste too");
    keys.forget();
    assert_eq!(keys.wait(), 0);
    // Handed over again at once: the helper's word for the old ones comes only now.
    let new = keys.number();
    keys.done(1);
    keys.done(2);
    assert_eq!(keys.wait(), 1, "the new one waits still");
    keys.done(new);
    assert_eq!(keys.wait(), 0);
}
