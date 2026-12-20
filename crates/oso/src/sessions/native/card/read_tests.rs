//! What of a plan's card is read (ADR 0182, "Reading"): its lines as bytes of the plan, what was read
//! kept as it is broken anew or shown whole, and what its keys say meanwhile.
//!
//! Must not depend on: the app or the clock; the tests show the card's lines, and give the times.

use std::time::{Duration, Instant};

use super::{Card, Question};
use crate::sessions::native::request::reading::{Left, READ_AFTER, Row, View};

/// A plan of `rows` rows, each `step N`, and a word to break where the card is narrow.
fn plan(rows: usize, cut: bool) -> Question {
    let plan = (0..rows).map(|n| format!("step {n} of\tthe plan\r\n"));
    let plan = plan.collect::<String>() + "それだけ";
    Question::new(Card::Plan { plan, cut })
}

/// `question`'s lines as its window shows them, `rows` of them from `top` on.
fn view(question: &Question, top: usize, rows: usize) -> View {
    let row = |at: usize| {
        let (bytes, cells) = question.line(top + at)?;
        Some(Row {
            start: bytes.start,
            end: bytes.end,
            at,
            cells,
            under: None,
        })
    };
    View {
        window: None,
        columns: 200,
        wraps: true,
        across: false,
        attended: true,
        rows: (0..rows).filter_map(row).collect(),
    }
}

/// `question`'s card was on screen from `now` on for long enough.
fn read(question: &mut Question, (top, rows): (usize, usize), now: Instant) -> Instant {
    let view = view(question, top, rows);
    question.reading.look(&view, true, now);
    let now = now + READ_AFTER;
    question.reading.look(&view, true, now);
    now + Duration::from_millis(1)
}

/// The bytes of the plan that a card's lines hold follow one another from its start to its end, page by
/// page and whole, at any width, and no line but Claude's holds any.
#[test]
fn a_cards_lines_hold_the_plans_bytes_one_after_another() {
    for width in [20, 24, 80] {
        let mut question = plan(30, false);
        let Card::Plan { plan: text, .. } = question.card.clone();
        for whole in [false, true] {
            question.whole = whole;
            let shown = question.shown(width, 60);
            let mut past = 0;
            for (at, said) in shown.text.lines().enumerate() {
                let Some((bytes, cells)) = question.line(at) else {
                    assert!(said.starts_with(['╭', '├', '╰']), "{width}: {said}");
                    continue;
                };
                assert_eq!(bytes.start, past, "{width} {whole}: {said}");
                assert!(cells < width, "{said}");
                // What a row says is of its bytes.
                let said = said[..].trim_start_matches(['│', '┊', ' ']);
                let word = said.split([' ', '│']).next().unwrap();
                assert!(
                    text[bytes.start..bytes.end.min(text.len())].contains(word),
                    "{said}"
                );
                past = bytes.end;
            }
            let last = question.line(1 + shown.rows);
            assert_eq!(last, None);
            assert!(!whole || past > text.len(), "{width}: all of it");
        }
    }
}

/// A plan of several pages is approved once each was on screen, and at its end; before, what is left is
/// its first row not read, which the card turns to.
#[test]
fn a_plan_is_read_page_by_page_to_its_end() {
    let mut question = plan(30, false);
    let first = question.shown(80, 12);
    assert!(first.text.contains(" y  read on") && first.text.contains(" C-u y  unread"));
    assert!(!first.text.contains(" a "), "{}", first.text);
    assert_eq!(question.left(), Some(Left::Unread(0)));
    let mut now = read(&mut question, (0, 12), Instant::now());
    let Some(Left::Unread(at)) = question.left() else {
        panic!("{:?}", question.left());
    };
    // Its end alone is not enough: what is between is left.
    assert!(question.go_to_end());
    question.shown(80, 12);
    now = read(&mut question, (0, 12), now);
    assert_eq!(question.left(), Some(Left::Unread(at)));
    let mut pages = 0;
    while let Some(Left::Unread(at)) = question.left() {
        assert!(question.go(at));
        let shown = question.shown(80, 12);
        assert!(question.line(1).is_some_and(|(bytes, _)| bytes.start <= at));
        now = read(&mut question, (0, shown.rows), now);
        pages += 1;
        assert!(pages < 10, "it goes on");
    }
    // All of it read, with its last row out of view or in it.
    assert!(question.reading.all_read());
    assert!(question.go_to_end());
    let last = question.shown(80, 12);
    assert!(last.text.contains(" y  approve") && last.text.contains(" a  accept edits"));
    read(&mut question, (0, 12), now);
    assert_eq!(question.left(), None);
    question.turn(-1);
    question.shown(80, 12);
    read(&mut question, (0, 12), now);
    assert_eq!(question.left(), Some(Left::End));
}

/// What was read stays so at another width, and as the card is shown whole.
#[test]
fn what_was_read_of_a_plan_is_kept_at_another_width_and_whole() {
    let mut question = plan(30, false);
    question.shown(80, 12);
    let now = read(&mut question, (0, 12), Instant::now());
    let lines = question.reading.lines();
    assert!(lines.0 > 5 && lines.0 < lines.1, "{lines:?}");
    question.shown(24, 12);
    assert_eq!(question.reading.lines(), lines);
    question.whole = true;
    let whole = question.shown(24, 12);
    assert!(whole.text.contains("once read"), "{}", whole.text);
    read(&mut question, (0, whole.rows), now);
    assert!(question.reading.all_read());
    assert_eq!(question.left(), None);
    assert!(!question.shown(24, 12).text.contains("once read"));
}

/// What is past the most rows a card has is in none of them: the card stays as it is, and says so.
#[test]
fn what_no_row_of_a_card_holds_is_not_gone_to() {
    let mut question = plan(super::MAX_WHOLE + 5, false);
    question.whole = true;
    let whole = question.shown(80, 12);
    read(&mut question, (0, whole.rows), Instant::now());
    let Some(Left::Unread(at)) = question.left() else {
        panic!("{:?}", question.left());
    };
    assert!(!question.go(at) && question.whole);
    assert!(question.go(0) && !question.whole);
}

/// A plan oso cut is never all read, whatever was on screen; and one with nothing in it is, once it was.
#[test]
fn a_cut_plan_is_never_all_read_and_an_empty_one_is() {
    let mut question = plan(3, true);
    let shown = question.shown(80, 40);
    assert!(shown.text.contains(" C-u y  unread"), "{}", shown.text);
    read(&mut question, (0, shown.rows), Instant::now());
    assert_eq!(question.left(), Some(Left::Hidden));
    for text in ["", "\n", "a\n"] {
        let plan = text.to_owned();
        let mut question = Question::new(Card::Plan { plan, cut: false });
        let shown = question.shown(80, 40);
        assert!(question.left().is_some());
        read(&mut question, (0, shown.rows), Instant::now());
        assert_eq!(question.left(), None, "{text:?}");
    }
}
