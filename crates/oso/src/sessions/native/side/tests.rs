//! A native session's side questions (ADR 0239): `/btw` typed, the question in flight to its
//! end, and what goes back in `history`.
//!
//! Must not depend on: the app or a process; the tests give the instants.

use std::time::{Duration, Instant};

use serde_json::Value;

use super::{
    ANSWER_WAIT, Changed, Exchange, Failure, Line, MAX_HISTORY, MAX_HISTORY_BYTES, MAX_KEPT,
    Outcome, Refusal, Side, Typed, typed,
};
use crate::sessions::driver::claude::wire::control::Answer;
use crate::sessions::driver::claude::wire::side::{Fallback, Progress, SideAnswer};
use crate::sessions::native::control::Control;
use crate::sessions::native::control::tests::on;

fn value(line: Line) -> Value {
    serde_json::from_str(&line.into_text()).unwrap()
}

fn said(text: &str) -> SideAnswer {
    SideAnswer {
        text: Some(text.to_owned()),
        ..SideAnswer::default()
    }
}

/// Asks `question` and answers it with `answer`: the id it went with.
fn asked_and_answered(side: &mut Side, control: &mut Control, question: &str, answer: &str) {
    let now = Instant::now();
    let id = id(value(side.ask(Some(control), question, now).unwrap()));
    assert!(side.answered(id, None, Some(&said(answer))));
}

fn id(line: Value) -> u64 {
    let id = line["request_id"].as_str().unwrap();
    id.strip_prefix("oso-").unwrap().parse().unwrap()
}

#[test]
fn btw_is_matched_as_the_terminal_matches_it() {
    assert_eq!(typed("/btw why?"), Some(Typed::Question("why?")));
    assert_eq!(
        typed("  \n/BTW  why\nnot?  "),
        Some(Typed::Question("why\nnot?"))
    );
    assert_eq!(typed("/btw\twhy"), Some(Typed::Question("why")));
    assert_eq!(typed("/btw"), Some(Typed::Bare));
    assert_eq!(typed("/btw   \n "), Some(Typed::Bare));
    assert_eq!(typed("/btwx why"), None);
    assert_eq!(typed("/bt"), None);
    assert_eq!(typed("why /btw"), None);
    assert_eq!(typed("/b\u{e9}w"), None);
    assert_eq!(typed("/bt\u{e9}"), None, "not cut inside a character");
    assert_eq!(typed(""), None);
}

#[test]
fn a_question_goes_on_tier_2_alone_and_one_at_a_time() {
    let now = Instant::now();
    let mut side = Side::default();
    assert_eq!(side.ask(None, "why?", now), Err(Refusal::NoControl));
    let mut tier_1 = Control::started(now);
    assert_eq!(
        side.ask(Some(&mut tier_1), "why?", now),
        Err(Refusal::Starting),
        "initialize not answered yet"
    );
    assert!(tier_1.due(now + Duration::from_secs(3600)).is_some());
    assert_eq!(
        side.ask(Some(&mut tier_1), "why?", now),
        Err(Refusal::NoControl),
        "nor in time"
    );
    let mut control = on(now);
    assert_eq!(
        side.ask(Some(&mut control), " \n", now),
        Err(Refusal::Empty)
    );

    let line = value(side.ask(Some(&mut control), "  why?\n", now).unwrap());
    assert_eq!(line["request"]["subtype"], "side_question");
    assert_eq!(line["request"]["question"], "why?");
    assert_eq!(line["request"].get("history"), None);
    let waiting = side.waiting().unwrap();
    assert_eq!((waiting.question.as_str(), waiting.since), ("why?", now));
    assert_eq!(side.deadline(), Some(now + ANSWER_WAIT));
    assert_eq!(
        side.ask(Some(&mut control), "and?", now),
        Err(Refusal::Busy)
    );
    assert!(!side.unread());
}

#[test]
fn answers_go_to_the_question_in_flight_by_its_id() {
    let now = Instant::now();
    let mut control = on(now);
    let mut side = Side::default();
    let asked = id(value(side.ask(Some(&mut control), "why?", now).unwrap()));
    assert!(!side.progress(asked + 1, Progress::Started));
    assert!(side.progress(
        asked,
        Progress::Retry {
            attempt: Some(2),
            max: Some(10)
        }
    ));
    assert_eq!(side.waiting().unwrap().retry, Some((Some(2), Some(10))));
    assert!(side.progress(asked, Progress::Started));
    assert_eq!(side.waiting().unwrap().retry, None);
    assert!(!side.answered(asked + 1, None, Some(&said("no"))));

    let fallback = Fallback {
        original_model: "a".to_owned(),
        fallback_model: "b".to_owned(),
        notice: "b answered".to_owned(),
    };
    let answer = SideAnswer {
        cut: true,
        fallback: Some(fallback.clone()),
        ..said("because")
    };
    assert!(side.answered(asked, None, Some(&answer)));
    assert!(!side.answered(asked, None, Some(&answer)), "once");
    assert_eq!(side.waiting(), None);
    assert_eq!(side.deadline(), None);
    assert!(side.unread());
    side.seen();
    assert!(!side.unread());
    let exchanges: Vec<&Exchange> = side.exchanges().collect();
    assert_eq!(
        exchanges,
        [&Exchange {
            question: "why?".to_owned(),
            outcome: Outcome::Answered {
                text: "because".to_owned(),
                cut: true,
                fallback: Some(fallback),
            },
        }]
    );
}

#[test]
fn each_answer_that_is_not_the_model_s_is_noted() {
    let now = Instant::now();
    let mut control = on(now);
    let cases = [
        (
            Some("Unsupported control request subtype: side_question"),
            None,
            Outcome::Failed(Failure::Unsupported),
        ),
        (
            Some("Session is shutting down"),
            None,
            Outcome::Failed(Failure::Refused("Session is shutting down".to_owned())),
        ),
        (None, None, Outcome::Failed(Failure::NoAnswer)),
        (
            None,
            Some(SideAnswer::default()),
            Outcome::Failed(Failure::NoAnswer),
        ),
        (None, Some(said(" \n")), Outcome::Failed(Failure::NoAnswer)),
        (
            None,
            Some(SideAnswer {
                synthetic: true,
                ..said("(API error: Not logged in)")
            }),
            Outcome::Synthetic("(API error: Not logged in)".to_owned()),
        ),
    ];
    for (error, answer, outcome) in cases {
        let mut side = Side::default();
        let asked = id(value(side.ask(Some(&mut control), "q", now).unwrap()));
        assert!(side.answered(asked, error, answer.as_ref()));
        assert_eq!(side.exchanges().next().unwrap().outcome, outcome);
        assert!(side.unread());
    }
}

#[test]
fn a_cancel_or_a_time_out_forgets_the_id_and_tells_the_cli() {
    let now = Instant::now();
    let mut control = on(now);
    let mut side = Side::default();
    assert_eq!(side.cancel(Some(&mut control)), None);
    let asked = id(value(side.ask(Some(&mut control), "q", now).unwrap()));
    let cancel = value(side.cancel(Some(&mut control)).unwrap());
    assert_eq!(cancel["type"], "control_cancel_request");
    assert_eq!(id(cancel), asked);
    assert_eq!(
        side.exchanges().next().unwrap().outcome,
        Outcome::Failed(Failure::Cancelled)
    );
    assert!(!side.unread(), "the person cancelled it");
    // The CLI's answer to it comes to nothing.
    let late = Answer {
        id: Some(asked),
        error: Some("Side question cancelled".to_owned()),
        ..Answer::default()
    };
    assert_eq!(
        control.answered(&late),
        crate::sessions::native::control::Answered::Other
    );
    assert!(!side.answered(asked, late.error.as_deref(), None));

    let asked = id(value(side.ask(Some(&mut control), "q", now).unwrap()));
    let just_before = now + ANSWER_WAIT - Duration::from_millis(1);
    assert_eq!(side.due(Some(&mut control), just_before), None);
    let cancel = value(side.due(Some(&mut control), now + ANSWER_WAIT).unwrap());
    assert_eq!(id(cancel), asked);
    assert_eq!(
        side.exchanges().last().unwrap().outcome,
        Outcome::Failed(Failure::TimedOut)
    );
    assert!(side.unread());
    assert_eq!(side.due(Some(&mut control), now + 2 * ANSWER_WAIT), None);
    assert_eq!(side.deadline(), None);
}

#[test]
fn a_process_that_ends_ends_the_question() {
    let now = Instant::now();
    let mut control = on(now);
    let mut side = Side::default();
    side.ended();
    assert_eq!(side.exchanges().len(), 0);
    let _ = side.ask(Some(&mut control), "q", now).unwrap();
    side.ended();
    assert_eq!(
        side.exchanges().next().unwrap().outcome,
        Outcome::Failed(Failure::Ended)
    );
    let _ = side.ask(Some(&mut control), "q", now).unwrap();
    side.not_written(Some(&mut control));
    assert_eq!(side.waiting(), None);
    assert_eq!(side.exchanges().len(), 2);
}

#[test]
fn history_holds_the_model_s_answers_newest_within_their_bounds() {
    let now = Instant::now();
    let mut control = on(now);
    let mut side = Side::default();
    asked_and_answered(&mut side, &mut control, "one", "1");
    // Neither a failure nor the CLI's own text goes back.
    let asked = id(value(side.ask(Some(&mut control), "two", now).unwrap()));
    side.answered(asked, Some("no"), None);
    let asked = id(value(side.ask(Some(&mut control), "three", now).unwrap()));
    let synthetic = SideAnswer {
        synthetic: true,
        ..said("(API error)")
    };
    side.answered(asked, None, Some(&synthetic));
    let asked = id(value(side.ask(Some(&mut control), "four", now).unwrap()));
    let noticed = SideAnswer {
        fallback: Some(Fallback {
            notice: "another model".to_owned(),
            ..Fallback::default()
        }),
        ..said("4")
    };
    side.answered(asked, None, Some(&noticed));

    let line = value(side.ask(Some(&mut control), "five", now).unwrap());
    assert_eq!(
        line["request"]["history"],
        serde_json::json!([
            {"question": "one", "response": "1"},
            {"question": "four", "response": "4", "fallback_notice": "another model"},
        ])
    );
    side.answered(id(line), None, Some(&said("5")));

    // The last ten, oldest first.
    for n in 6..20 {
        asked_and_answered(&mut side, &mut control, &format!("q{n}"), &n.to_string());
    }
    let line = value(side.ask(Some(&mut control), "next", now).unwrap());
    let history = line["request"]["history"].as_array().unwrap();
    assert_eq!(history.len(), MAX_HISTORY);
    assert_eq!(history[0]["question"], "q10");
    assert_eq!(history[MAX_HISTORY - 1]["question"], "q19");
    side.answered(id(line), None, Some(&said("x")));

    // Within their bytes: a long answer leaves out those before it.
    let long = "a".repeat(MAX_HISTORY_BYTES / 2);
    asked_and_answered(&mut side, &mut control, "long", &long);
    asked_and_answered(&mut side, &mut control, "longer", &long);
    let line = value(side.ask(Some(&mut control), "next", now).unwrap());
    let history = line["request"]["history"].as_array().unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0]["question"], "longer");
    side.answered(id(line), None, Some(&said("x")));

    side.clear();
    assert_eq!(side.exchanges().len(), 0);
    assert!(!side.unread());
    let line = value(side.ask(Some(&mut control), "fresh", now).unwrap());
    assert_eq!(line["request"].get("history"), None);
}

#[test]
fn at_most_max_kept_exchanges_are_kept() {
    let now = Instant::now();
    let mut control = on(now);
    let mut side = Side::default();
    for n in 0..MAX_KEPT + 5 {
        asked_and_answered(&mut side, &mut control, &format!("q{n}"), "a");
    }
    assert_eq!(side.exchanges().len(), MAX_KEPT);
    assert_eq!(side.exchanges().next().unwrap().question, "q5");
    // The control layer waits for none of them.
    assert_eq!(control.deadline(), None);
}

#[test]
fn what_changed_is_taken_once_and_an_end_outweighs_a_wait() {
    let now = Instant::now();
    let mut control = on(now);
    let mut side = Side::default();
    assert_eq!(side.take_changed(), None);
    let asked = id(value(side.ask(Some(&mut control), "q", now).unwrap()));
    assert!(side.changed());
    assert_eq!(side.take_changed(), Some(Changed::Waiting));
    assert_eq!(side.take_changed(), None);
    assert!(!side.progress(asked + 1, Progress::Started), "not its");
    assert_eq!(side.take_changed(), None);
    side.answered(asked, None, Some(&said("a")));
    side.progress(asked, Progress::Started);
    assert_eq!(side.take_changed(), Some(Changed::Ended));
    // A process's end with nothing in flight changes nothing.
    side.ended();
    assert_eq!(side.take_changed(), None);
    side.clear();
    assert_eq!(side.take_changed(), Some(Changed::Waiting));
}
