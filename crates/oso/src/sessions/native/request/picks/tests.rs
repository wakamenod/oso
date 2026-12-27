//! A call's questions answered together (ADR 0310): the spots and the mark's moves, taking,
//! toggling and digits, own words in place of a pick or after the picks, and the answers once each
//! question has one.
//!
//! Must not depend on: the app; the tests give the questions.

use super::{Picks, Spot, Step};
use crate::sessions::driver::event::ask::Choices;

fn asked(question: &str, options: &[&str], multi: bool) -> Choices {
    Choices {
        question: question.to_owned(),
        header: String::new(),
        options: (options.iter())
            .map(|label| ((*label).to_owned(), String::new()))
            .collect(),
        multi,
        others: Vec::new(),
    }
}

/// Platforms (several), then a toolchain (one).
fn two() -> Picks {
    Picks::new(vec![
        asked("Which platforms?", &["Linux", "macOS", "Windows"], true),
        asked("Which toolchain?", &["stable", "beta"], false),
    ])
}

fn option(question: usize, option: usize) -> Spot {
    Spot::Option { question, option }
}

#[test]
fn the_spots_are_each_questions_options_and_other_then_send() {
    let picks = two();
    let spots = picks.spots();
    assert_eq!(
        spots,
        [
            option(0, 0),
            option(0, 1),
            option(0, 2),
            Spot::Other(0),
            option(1, 0),
            option(1, 1),
            Spot::Other(1),
            Spot::Send,
        ]
    );
    assert!(!picks.sends_on_pick());
}

#[test]
fn one_single_choice_question_has_no_send_and_a_pick_sends() {
    let mut picks = Picks::new(vec![asked("Which?", &["A", "B"], false)]);
    assert!(picks.sends_on_pick());
    assert_eq!(picks.spots().last(), Some(&Spot::Other(0)));
    assert_eq!(picks.pick(2), Step::Sends);
    assert_eq!(picks.answer(0).as_deref(), Some("B"));
    // One multi-choice question still has its Send.
    let multi = Picks::new(vec![asked("Which?", &["A", "B"], true)]);
    assert!(!multi.sends_on_pick());
    assert_eq!(multi.spots().last(), Some(&Spot::Send));
}

#[test]
fn the_mark_moves_across_every_question_and_stops_at_the_ends() {
    let mut picks = two();
    assert!(!picks.move_spot(-1));
    assert!(picks.move_spot(4));
    assert_eq!(picks.spot(), option(1, 0));
    assert!(picks.move_spot(100));
    assert_eq!(picks.spot(), Spot::Send);
    assert!(!picks.move_spot(1));
    assert!(picks.move_spot(-2));
    assert_eq!(picks.spot(), option(1, 1));
}

#[test]
fn a_jump_goes_to_a_questions_first_option() {
    let mut picks = two();
    assert!(picks.jump(1));
    assert_eq!(picks.spot(), option(1, 0));
    assert!(!picks.jump(1));
    picks.move_spot(100);
    assert!(picks.jump(-1));
    assert_eq!(picks.spot(), option(1, 0));
    assert!(picks.jump(-1));
    assert_eq!(picks.spot(), option(0, 0));
    assert!(!picks.jump(-1));
    // Forward from Send goes nowhere.
    picks.move_spot(100);
    assert!(!picks.jump(1));
    // Straight to a question, as a send refused for it shows it.
    assert!(picks.go_to(1));
    assert_eq!(picks.spot(), option(1, 0));
    assert!(!picks.go_to(1) && !picks.go_to(2));
    // A press on a row puts it there, on no spot that is not the float's.
    assert!(picks.mark(option(0, 1)) && picks.spot() == option(0, 1));
    assert!(!picks.mark(option(0, 1)) && !picks.mark(option(0, 9)));
}

#[test]
fn taking_toggles_in_a_multi_question_and_replaces_in_a_single_one() {
    let mut picks = two();
    assert_eq!(picks.take(), Step::Toggled);
    picks.move_spot(2);
    assert_eq!(picks.take(), Step::Toggled);
    assert_eq!(picks.answer(0).as_deref(), Some("Linux, Windows"));
    assert_eq!(picks.take(), Step::Toggled);
    assert_eq!(picks.answer(0).as_deref(), Some("Linux"));
    picks.jump(1);
    assert_eq!(picks.take(), Step::Taken);
    picks.move_spot(1);
    assert_eq!(picks.take(), Step::Taken);
    assert_eq!(picks.answer(1).as_deref(), Some("beta"));
    assert!(!picks.picked(1, 0));
}

#[test]
fn multi_picks_are_given_in_the_options_order() {
    let mut picks = two();
    assert_eq!(picks.pick(3), Step::Toggled);
    assert_eq!(picks.pick(1), Step::Toggled);
    assert_eq!(picks.answer(0).as_deref(), Some("Linux, Windows"));
}

#[test]
fn a_digit_picks_in_the_question_at_the_mark_and_moves_the_mark() {
    let mut picks = two();
    picks.move_spot(3);
    assert_eq!(picks.spot(), Spot::Other(0));
    assert_eq!(picks.pick(2), Step::Toggled);
    assert_eq!(picks.spot(), option(0, 1));
    assert!(picks.picked(0, 1));
    assert_eq!(picks.pick(4), Step::NoOption(4));
    assert_eq!(picks.pick(0), Step::NoOption(0));
    assert_eq!(picks.spot(), option(0, 1));
    picks.move_spot(100);
    assert_eq!(picks.pick(1), Step::Nothing);
}

#[test]
fn in_a_single_question_own_words_replace_the_pick_and_a_pick_replaces_the_words() {
    let mut picks = two();
    picks.jump(1);
    picks.pick(1);
    assert!(picks.set_own(1, "  nightly  "));
    assert_eq!(picks.answer(1).as_deref(), Some("nightly"));
    assert!(!picks.picked(1, 0));
    assert!(!picks.set_own(1, "nightly"));
    picks.pick(2);
    assert_eq!(picks.own(1), None);
    assert_eq!(picks.answer(1).as_deref(), Some("beta"));
    // Blank words take an own answer away, and keep the picks.
    picks.set_own(1, "nightly");
    assert!(picks.set_own(1, "   "));
    assert_eq!(picks.answer(1), None);
    assert!(!picks.set_own(1, ""));
}

#[test]
fn in_a_multi_question_own_words_come_after_the_picks_and_neither_drops_the_other() {
    let mut picks = two();
    picks.pick(3);
    assert!(picks.set_own(0, "  only BSD  "));
    assert!(picks.picked(0, 2));
    assert_eq!(picks.answer(0).as_deref(), Some("Windows, only BSD"));
    // A toggle keeps the words, which stay last whatever the options' order.
    picks.pick(1);
    assert_eq!(picks.own(0), Some("only BSD"));
    assert_eq!(picks.answer(0).as_deref(), Some("Linux, Windows, only BSD"));
    picks.pick(1);
    picks.pick(3);
    assert_eq!(picks.answer(0).as_deref(), Some("only BSD"));
    // Own words alone answer it; blank ones take them away and keep the picks.
    assert_eq!(picks.unanswered(), Some(1));
    picks.pick(2);
    assert!(picks.set_own(0, " "));
    assert_eq!(picks.own(0), None);
    assert_eq!(picks.answer(0).as_deref(), Some("macOS"));
    picks.pick(2);
    assert_eq!(picks.answer(0), None);
}

#[test]
fn other_and_send_are_the_callers_to_carry_out() {
    let mut picks = two();
    picks.move_spot(3);
    assert_eq!(picks.take(), Step::Other(0));
    picks.move_spot(100);
    assert_eq!(picks.take(), Step::Send);
}

#[test]
fn answers_come_once_every_question_has_one() {
    let mut picks = two();
    assert_eq!(picks.unanswered(), Some(0));
    assert_eq!(picks.answered(), None);
    picks.pick(2);
    assert_eq!(picks.unanswered(), Some(1));
    assert_eq!(picks.answered_count(), 1);
    picks.jump(1);
    picks.pick(1);
    assert_eq!(picks.unanswered(), None);
    let answered = picks.answered().unwrap();
    assert_eq!(answered.len(), 2);
    assert_eq!(answered[0].answer, "macOS");
    assert_eq!(answered[1].question, "Which toolchain?");
    assert_eq!(answered[1].answer, "stable");
    // Toggled off, a multi question has no answer again.
    picks.jump(-1);
    picks.pick(2);
    assert_eq!(picks.unanswered(), Some(0));
}

/// The mark starts and lands on the row to write in where a question offers nothing, a digit picks
/// nothing there, and such a call is sent by its `Send` row.
#[test]
fn a_question_with_no_options_takes_own_words_alone() {
    let mut picks = Picks::new(vec![asked("What name?", &[], false)]);
    assert_eq!(picks.spots(), [Spot::Other(0), Spot::Send]);
    assert_eq!(picks.spot(), Spot::Other(0));
    assert_eq!(picks.pick(1), Step::NoOption(1));
    assert_eq!(picks.take(), Step::Other(0));
    assert!(picks.answered().is_none());
    assert!(picks.set_own(0, "tidy"));
    assert!(!picks.sends_on_pick() && picks.answered().is_some());

    let mut picks = Picks::new(vec![
        asked("Which?", &["A", "B"], false),
        asked("What name?", &[], true),
    ]);
    assert!(picks.jump(1));
    assert_eq!(picks.spot(), Spot::Other(1));
}

/// An option past the ninth is taken by the mark.
#[test]
fn the_mark_takes_an_option_that_no_digit_does() {
    let labels: Vec<String> = (1..=99).map(|at| at.to_string()).collect();
    let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
    let mut picks = Picks::new(vec![asked("Which?", &labels, true)]);
    assert!(picks.move_spot(98));
    assert_eq!(picks.take(), Step::Toggled);
    assert_eq!(picks.answer(0).as_deref(), Some("99"));
}
