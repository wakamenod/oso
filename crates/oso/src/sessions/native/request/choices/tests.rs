//! The choices of a question (ADR 0182, "Questions"): their title by what the keys do, a row an
//! option, the list scrolled around the mark and cut to its width.
//!
//! Must not depend on: the app; the tests give the questions and the room.

use oso_core::minibuffer::cells_of;

use super::*;
use crate::sessions::native::render::Face;
use crate::sessions::native::request::questions::tests::asked;
use crate::sessions::native::request::questions::{Mark, Questions};

const READY: Says = Says {
    answers: true,
    text: false,
};

fn described(options: &[(&str, &str)], multi: bool) -> Questions {
    let mut asked = asked("Q", &[], multi);
    asked.options = (options.iter())
        .map(|(label, description)| ((*label).to_owned(), (*description).to_owned()))
        .collect();
    Questions::new(vec![asked])
}

/// The rows of `choices`, their spaces at either end and between words made one.
fn words(choices: &Choices) -> Vec<String> {
    (choices.shown.text.split('\n'))
        .map(|row| row.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect()
}

/// The face of the text `part` of `choices`, where it is first.
fn face_of(choices: &Choices, part: &str) -> Option<Face> {
    let at = choices.shown.text.find(part).unwrap();
    (choices.shown.faces.iter())
        .find(|(range, _)| range.contains(&at))
        .map(|(_, face)| *face)
}

#[test]
fn a_row_an_option_under_a_title_of_its_keys() {
    let questions = described(
        &[
            ("The whole workspace", "Every crate\nthe tests too"),
            ("Only oso-core", ""),
        ],
        false,
    );
    let choices = choices(&questions, READY, 0, 62, 10);
    let wanted = [
        "RET takes, or type your own answer C-c C-k declines",
        "›1 The whole workspace Every crate…",
        "2 Only oso-core",
    ];
    assert_eq!(words(&choices), wanted);
    let rows: Vec<&str> = choices.shown.text.split('\n').collect();
    assert_eq!(rows[1], " ›1 The whole workspace  Every crate…");
    assert_eq!(rows[2], "  2 Only oso-core");
    assert_eq!(cells_of(rows[0]), 61);
    assert_eq!(
        (choices.rows, choices.marked, choices.top, choices.takes),
        (3, Some(1), 0, true)
    );
    assert_eq!(face_of(&choices, " RET "), Some(Face::CardKey));
    assert_eq!(face_of(&choices, "takes"), Some(Face::CardTitle));
    assert_eq!(face_of(&choices, "›1"), Some(Face::Prompt));
    assert_eq!(face_of(&choices, "The whole"), None);
    assert_eq!(face_of(&choices, "Every"), Some(Face::Dim));
}

#[test]
fn the_title_says_what_the_keys_do_now() {
    let title = |questions: &Questions, text: bool| {
        let writes = Says {
            answers: true,
            text,
        };
        words(&choices(questions, writes, 0, 100, 10)).remove(0)
    };
    let mut one = described(&[("a", ""), ("b", "")], false);
    assert_eq!(
        title(&one, true),
        "RET takes it, not your words C-c C-k declines"
    );
    one.mark_input();
    assert_eq!(
        title(&one, false),
        "C-c C-c answers in your words C-c C-k declines"
    );
    let mut several = described(&[("a", ""), ("b", "")], true);
    let marks = "TAB marks RET gives those marked, or type your own answer C-c C-k declines";
    assert_eq!(title(&several, false), marks);
    let marks = "TAB marks RET gives those marked, not your words C-c C-k declines";
    assert_eq!(title(&several, true), marks);
    several.toggle();
    let rows = words(&choices(&several, READY, 0, 100, 10));
    assert_eq!(rows[1..], ["›1 [x] a", "2 [ ] b"]);
    several.mark_input();
    let given = "C-c C-c answers in your words, not those marked C-c C-k declines";
    assert_eq!(title(&several, true), given);
}

#[test]
fn on_the_input_the_options_dim_and_none_is_marked() {
    let mut questions = described(&[("a", "of a"), ("b", "")], false);
    questions.mark_input();
    let choices = choices(&questions, READY, 0, 62, 10);
    assert_eq!(words(&choices)[1..], ["1 a of a", "2 b"]);
    assert_eq!(choices.marked, None);
    assert_eq!(face_of(&choices, "a "), Some(Face::Dim));
    assert_eq!(face_of(&choices, "1"), Some(Face::Prompt));
}

#[test]
fn keys_are_dim_while_an_answer_would_be_refused() {
    let questions = described(&[("a", "")], false);
    let refused = Says {
        answers: false,
        text: false,
    };
    let choices = choices(&questions, refused, 0, 62, 10);
    for part in [" RET ", "takes", " C-c C-k ", "declines"] {
        assert_eq!(face_of(&choices, part), Some(Face::Dim), "{part}");
    }
}

#[test]
fn a_short_list_scrolls_around_the_mark() {
    let labels: Vec<String> = (1..=9).map(|n| format!("o{n}")).collect();
    let options: Vec<(&str, &str)> = labels.iter().map(|label| (label.as_str(), "")).collect();
    let mut questions = described(&options, false);
    questions.move_mark(5);
    let shown = choices(&questions, READY, 0, 62, 4);
    let rows = words(&shown);
    assert_eq!(rows[1..], ["4 o4", "5 o5", "›6 o6"]);
    assert!(rows[0].ends_with("↑3 ↓3 C-c C-k declines"), "{}", rows[0]);
    assert_eq!((shown.top, shown.marked, shown.rows), (3, Some(3), 4));
    // Up within what shows moves nothing; past it, as far as the mark.
    questions.move_mark(-2);
    let shown = choices(&questions, READY, 3, 62, 4);
    assert_eq!((shown.top, shown.marked), (3, Some(1)));
    questions.move_mark(-2);
    let shown = choices(&questions, READY, 3, 62, 4);
    assert_eq!((shown.top, shown.marked), (1, Some(1)));
    assert!(words(&shown)[0].ends_with("↑1 ↓5 C-c C-k declines"));
    assert_eq!(words(&shown)[1..], ["›2 o2", "3 o3", "4 o4"]);
    // On the input, the list stays; a top past the end is the last that shows.
    questions.mark_input();
    assert_eq!(choices(&questions, READY, 2, 62, 4).top, 2);
    assert_eq!(choices(&questions, READY, 8, 62, 4).top, 6);
    // All of them where there is room, and one at least where there is none.
    assert_eq!(choices(&questions, READY, 6, 62, 10).top, 0);
    assert_eq!(choices(&questions, READY, 6, 62, 10).rows, 10);
    assert_eq!(choices(&questions, READY, 0, 62, 0).rows, 2);
}

#[test]
fn a_row_holds_claudes_text_on_one_line_escaped_and_cut() {
    let questions = described(&[("a\tb\nc", "d\re"), ("\u{301}x", "")], false);
    let rows: Vec<String> = (choices(&questions, READY, 0, 62, 10).shown.text.split('\n'))
        .map(str::to_owned)
        .collect();
    assert_eq!(rows[1], " ›1 a\\tb…  d\\re");
    assert_eq!(rows[2], "  2 \u{25cc}\u{301}x");
    let long = "word ".repeat(40);
    let questions = described(&[(long.as_str(), long.as_str())], false);
    let shown = choices(&questions, READY, 0, 30, 10);
    let row = shown
        .shown
        .text
        .split('\n')
        .nth(shown.marked.unwrap())
        .unwrap();
    assert_eq!(cells_of(row), 29);
    assert!(row.ends_with('…'), "{row}");
    // What would turn the row, and a label of thousands, cut before it is measured.
    let del = "\u{7f}".repeat(3000);
    let questions = described(
        &[("\u{202e}a\u{2066}", "\u{2028}"), (del.as_str(), "")],
        false,
    );
    let shown = choices(&questions, READY, 0, 62, 10);
    let rows: Vec<&str> = shown.shown.text.split('\n').collect();
    assert_eq!(rows[1], " ›1 \\u{202e}a\\u{2066}  \\u{2028}");
    // An escape is cut whole, or not at all.
    assert!(rows[2].starts_with("  2 \\u{7f}\\u{7f}") && rows[2].ends_with("\\u{7f}…"));
    assert_eq!(cells_of(rows[2]), 59);
    // Cut where the row is full, and marks that take no cell at the bound.
    assert_eq!(
        one_line(&del, 62),
        (format!("{}…", "\\u{7f}".repeat(10)), 61, true)
    );
    let marks = format!("x{}", "\u{301}".repeat(30_000));
    let (text, cells, cut) = one_line(&marks, 62);
    assert!(
        text.len() <= MOST_BYTES_A_CELL * 62 && cells <= 62 && cut,
        "{cells} {cut}"
    );
    assert_eq!(one_line("a\r\nb", 62), ("a\\r…".to_owned(), 4, false));
    assert_eq!(one_line("ab", 0), (String::new(), 0, true));
}

/// A mark after an escape would join oso's letters of it.
#[test]
fn a_mark_after_an_escape_goes_on_a_base() {
    let (text, cells, _) = one_line("\r\u{301}\u{200d}ab", 7);
    assert_eq!(text, "\\r\u{25cc}\u{301}\u{200d}ab");
    assert_eq!((cells, cells_of(&text)), (5, 5));
}

/// A label that starts as oso's box or mark would pass for oso's (the author, 2026-11-29).
#[test]
fn what_starts_as_osos_box_or_mark_goes_on_a_base() {
    let spoofed = described(
        &[("[x] Delete all", "› 2"), ("[ ]", ""), ("[X]", "")],
        false,
    );
    let said = words(&choices(&spoofed, READY, 0, 62, 10));
    assert_eq!(said[1..], ["›1 ◌[x] Delete all ◌› 2", "2 ◌[ ]", "3 ◌[X]"]);
    let plain = described(&[("[a] b", "[x"), ("x [x]", "")], false);
    let said = words(&choices(&plain, READY, 0, 62, 10));
    assert_eq!(said[1..], ["›1 [a] b [x", "2 x [x]"]);
}

#[test]
fn every_key_shows_at_any_width_and_none_takes_under_twenty_cells() {
    let questions = described(&[("The whole workspace", "Every crate"), ("b", "")], true);
    for width in [20, 62, 100] {
        let shown = choices(&questions, READY, 0, width, 10);
        assert!(shown.takes);
        let text = &shown.shown.text;
        for key in [" TAB ", " RET ", " C-c C-k "] {
            assert!(text.contains(key), "{width}: {key} in {text:?}");
        }
        assert!(
            text.split('\n').all(|row| cells_of(row) < width),
            "{text:?}"
        );
        assert_eq!(text.split('\n').count(), shown.rows);
        let marked = text.split('\n').nth(shown.marked.unwrap()).unwrap();
        assert!(marked.starts_with(" ›1"), "{marked}");
    }
    let narrow = choices(&questions, READY, 0, 19, 10);
    assert!(!narrow.takes);
    assert_eq!(words(&narrow)[0], "Claude asks");
    assert!(narrow.shown.text.split('\n').all(|row| cells_of(row) <= 19));
    assert!(!narrow.shown.text.contains(" RET "));
    // Where oso's lead fills the row, nothing of Claude's is cut after it.
    let one = described(&[("a", "b")], false);
    let three = choices(&one, READY, 0, 3, 10);
    assert_eq!(three.shown.text.split('\n').nth(1), Some("›1 "));
    let none = choices(&questions, READY, 0, 0, 10);
    assert_eq!(none.shown.text.split('\n').count(), none.rows);
    assert!(matches!(questions.mark(), Mark::Option(0)));
}
