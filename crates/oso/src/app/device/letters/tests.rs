//! Tests of the hint letters: their names, letters typed early, what each key does at each time, and
//! that nothing said tells what was typed during the search.
//!
//! Must not depend on: the editor, a window or a helper.

use oso_core::key::KeySequence;
use oso_device::message::Point;

use super::*;

fn keys(typed: &str) -> Vec<KeyPress> {
    if typed.is_empty() {
        return Vec::new();
    }
    typed.parse::<KeySequence>().unwrap().0
}

fn place(n: u16, field: bool) -> Place {
    let at = |far: u16| Point {
        x: 100 + far,
        y: 100 * (n + 1) + far,
    };
    Place::new(at(0), at(50), field).unwrap()
}

/// `count` things, of which those in `fields` take text.
fn things(count: u16, fields: &[u16]) -> Arc<Found> {
    Arc::new(Found {
        places: (0..count).map(|n| place(n, fields.contains(&n))).collect(),
        whole: true,
        moved: false,
    })
}

/// A search at which `typed` was typed, each key of which it took.
fn typed_early(typed: &str) -> Letters {
    let now = Instant::now();
    let mut letters = Letters::new(now);
    for key in keys(typed) {
        assert_eq!(letters.key(key, now), Next::Wait, "{typed}");
    }
    letters
}

fn finds(letters: &mut Letters, found: Arc<Found>) -> Next {
    letters.found(Ok(found), "iPhone 17", Instant::now())
}

fn types(letters: &mut Letters, key: &str) -> Next {
    letters.key(keys(key)[0], Instant::now())
}

fn ends(next: Next) -> String {
    match next {
        Next::Ends(why) => why,
        other => panic!("{other:?}"),
    }
}

fn names_shown(letters: &Letters) -> Vec<&str> {
    letters.shown().map(|(_, name)| name).collect()
}

#[test]
fn the_names_have_one_length_and_are_all_different() {
    for (count, length) in [(1, 1), (14, 1), (15, 2), (196, 2), (197, 3), (500, 3)] {
        let names = names(count);
        let different: std::collections::HashSet<_> = names.iter().collect();
        assert_eq!(different.len(), count);
        assert!(names.iter().all(|name| name.len() == length), "{count}");
    }
    assert_eq!(names(3), ["s", "a", "d"]);
    assert_eq!(names(15)[..2], ["ss", "sa"]);
}

#[test]
fn the_letters_show_after_the_search_and_a_whole_name_is_looked_at_and_tapped() {
    let mut letters = typed_early("");
    assert!(letters.searches() && letters.until().is_some());
    assert!(names_shown(&letters).is_empty());
    let Next::Shows(said) = finds(&mut letters, things(20, &[])) else {
        panic!("they show");
    };
    assert!(said.starts_with("Hint: type its letters"), "{said}");
    assert!(!letters.searches() && letters.until().is_none());
    assert_eq!(names_shown(&letters).len(), 20);
    assert_eq!(types(&mut letters, "A"), Next::Narrows("Hint: A".into()));
    assert_eq!(names_shown(&letters), ["as", "aa", "ad", "af", "aj", "ak"]);
    assert_eq!(types(&mut letters, "DEL"), Next::Narrows("Hint: ".into()));
    assert_eq!(names_shown(&letters).len(), 20);
    types(&mut letters, "a");
    assert_eq!(types(&mut letters, "d"), Next::Looks(16, false));
    assert!(names_shown(&letters).is_empty() && letters.until().is_some());
    let taps = letters.looked(Some(true), "iPhone 17");
    assert_eq!(taps, Next::Taps(place(16, false), Vec::new()));
    assert_eq!(letters.dropped(), None);
}

#[test]
fn a_key_that_is_no_letter_or_begins_no_name_ends_the_letters() {
    let show = || {
        let mut letters = typed_early("");
        finds(&mut letters, things(20, &[]));
        letters
    };
    for key in ["1", "RET", "C-x", "M-s", "C-s", "q"] {
        assert_eq!(ends(types(&mut show(), key)), GONE, "{key}");
    }
    for key in ["C-g", "ESC"] {
        assert_eq!(ends(types(&mut show(), key)), "Quit");
    }
    let mut letters = show();
    types(&mut letters, "a");
    assert_eq!(
        ends(types(&mut letters, "h")),
        "No hint has those letters",
        "the names go to AK"
    );
}

#[test]
fn letters_typed_early_tap_at_once_if_they_name_a_thing() {
    let mut letters = typed_early("a");
    assert_eq!(finds(&mut letters, things(3, &[])), Next::Looks(1, false));
    // What came after them is dropped, and it is said without a number.
    let mut letters = typed_early("a 1 2");
    assert_eq!(finds(&mut letters, things(3, &[])), Next::Looks(1, false));
    let taps = letters.looked(Some(true), "iPhone 17");
    assert_eq!(taps, Next::Taps(place(1, false), Vec::new()));
    assert_eq!(letters.dropped(), Some(DROPPED));
}

#[test]
fn letters_typed_early_that_only_begin_show_what_goes_on_so() {
    let mut letters = typed_early("s a DEL DEL a");
    let next = finds(&mut letters, things(20, &[]));
    assert_eq!(next, Next::Narrows("Hint: A".into()));
    assert_eq!(names_shown(&letters).len(), 6);
}

#[test]
fn letters_typed_early_that_begin_nothing_tap_nothing() {
    for typed in ["f", "s 1", "h h"] {
        let mut letters = typed_early(typed);
        let count = if typed == "f" { 3 } else { 20 };
        let said = ends(finds(&mut letters, things(count, &[])));
        assert!(said.contains("nothing was tapped"), "{said}");
        assert!(!said.contains('1') && !said.contains("HH"), "{said}");
    }
}

#[test]
fn a_field_gets_what_was_typed_after_its_letters_before_and_during_the_look() {
    let mut letters = typed_early("a H u n x DEL <left>");
    assert_eq!(finds(&mut letters, things(3, &[1])), Next::Looks(1, true));
    // From here on every key is the field's own.
    for key in ["2", "DEL", "ESC", "RET"] {
        assert_eq!(types(&mut letters, key), Next::Wait, "{key}");
    }
    let taps = letters.looked(Some(true), "iPhone 17");
    let kept = keys("H u n <left> 2 DEL ESC RET");
    assert_eq!(taps, Next::Taps(place(1, true), kept));
    assert_eq!(letters.dropped(), None);
}

#[test]
fn nothing_is_tapped_if_the_thing_moved_or_nothing_answers_and_what_was_typed_goes() {
    for (there, why) in [
        (Some(false), "It moved: nothing was tapped"),
        (None, "iPhone 17 did not answer: nothing was tapped"),
    ] {
        for (typed, fields, dropped) in [
            ("a", &[1][..], false),
            ("a 7", &[1], true),
            ("a 7", &[], true),
        ] {
            let mut letters = typed_early(typed);
            finds(&mut letters, things(3, fields));
            let said = ends(letters.looked(there, "iPhone 17"));
            assert!(said.starts_with(why), "{said}");
            assert_eq!(
                said.ends_with("what was typed was dropped"),
                dropped,
                "{said}"
            );
            assert!(!said.contains("17 7") && !said.contains("H7"), "{said}");
        }
    }
}

#[test]
fn a_key_before_the_tap_of_what_is_no_field_ends_it() {
    let looks = |fields| {
        let mut letters = typed_early("a");
        finds(&mut letters, things(3, fields));
        letters
    };
    for key in ["s", "DEL", "C-x", "ESC"] {
        let said = ends(types(&mut looks(&[]), key));
        assert_eq!(
            said, "Nothing was tapped, and that key did nothing",
            "{key}"
        );
    }
    for key in ["C-x", "M-v", "C-q"] {
        let said = ends(types(&mut looks(&[1]), key));
        assert_eq!(said, "Nothing was tapped, and what was typed was dropped");
    }
    for fields in [&[][..], &[1]] {
        assert_eq!(
            ends(types(&mut looks(fields), "C-g")),
            "Quit: nothing was tapped"
        );
    }
}

#[test]
fn during_the_search_a_key_oso_keeps_or_no_letter_at_first_ends_it() {
    for first in ["1", "RET", "DEL", "C-x", "M-s", "q", "é"] {
        assert_eq!(ends(types(&mut typed_early(""), first)), ENDED, "{first}");
    }
    for later in ["C-x", "C-c", "M-x", "M-v", "C-q", "s-d", "é"] {
        assert_eq!(
            ends(types(&mut typed_early("s 1"), later)),
            ENDED,
            "{later}"
        );
    }
    for typed in ["", "s 1"] {
        for key in ["C-g", "ESC"] {
            assert_eq!(ends(types(&mut typed_early(typed), key)), "Quit");
        }
    }
}

/// Dropping the newest alone would give a field a part of what was meant for it.
#[test]
fn more_than_is_kept_ends_it_with_nothing_tapped() {
    let mut letters = typed_early("s ".repeat(64).trim_end());
    assert_eq!(ends(types(&mut letters, "s")), TOO_MUCH);
    let mut letters = typed_early("a");
    finds(&mut letters, things(3, &[1]));
    for _ in 0..64 {
        assert_eq!(types(&mut letters, "s"), Next::Wait);
    }
    assert_eq!(ends(types(&mut letters, "s")), TOO_MUCH);
}

#[test]
fn each_way_a_search_gives_nothing_is_said_and_so_is_what_it_left_out() {
    let of = |found| ends(typed_early("s").found(found, "iPhone 17", Instant::now()));
    assert!(of(Err(NoElements::Silent)).starts_with("iPhone 17 did not answer"));
    assert!(of(Err(NoElements::Missing)).contains("Xcode or macOS"));
    assert!(of(Err(NoElements::Busy)).contains("M-x device-open"));
    assert!(of(Ok(things(0, &[]))).starts_with("Nothing to press was found"));
    let late = ends(typed_early("s").late("iPhone 17"));
    assert_eq!(
        late,
        "iPhone 17 did not answer, and what was typed was dropped"
    );
    for (whole, moved, says) in [
        (false, false, "Not the whole screen was searched"),
        (true, true, "The screen moves: some letters may be missing"),
        (false, true, "The screen moves: some letters may be missing"),
    ] {
        let found = |count| {
            Arc::new(Found {
                places: (0..count).map(|n| place(n, false)).collect(),
                whole,
                moved,
            })
        };
        let Next::Shows(said) = finds(&mut typed_early(""), found(3)) else {
            panic!("they show");
        };
        assert!(said.ends_with(says), "{said}");
        assert!(ends(finds(&mut typed_early(""), found(0))).ends_with(says));
    }
}

#[test]
fn a_second_end_of_a_search_or_a_look_nobody_waits_for_does_nothing() {
    let mut letters = typed_early("");
    assert_eq!(letters.looked(Some(true), "iPhone 17"), Next::Wait);
    finds(&mut letters, things(3, &[]));
    assert_eq!(finds(&mut letters, things(1, &[])), Next::Wait);
    assert_eq!(letters.late("iPhone 17"), Next::Wait);
    assert_eq!(names_shown(&letters).len(), 3);
}
