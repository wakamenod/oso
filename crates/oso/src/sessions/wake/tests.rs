//! The wakes' rules (ADR 0302, sections 3 to 5): which ends wake, how they join, the `all`
//! barrier, what holds a wake and the two windows.
//!
//! Must not depend on: the app; the tests give the instants.

use std::time::{Duration, Instant};

use super::{
    Ending, Failure, HOUR, Holds, IN_AN_HOUR, Kept, LostLetter, MAX_WORKERS, MINUTE, Next, Rule,
    State, TYPING_QUIET, Wakes, Why,
};
use crate::sessions::identity::SessionId;
use crate::sessions::native::letters::Outcome;

fn id(n: u8) -> SessionId {
    SessionId::from_random([n; 16])
}

fn end(n: u8, name: &str, state: State) -> Ending {
    Ending {
        worker: id(n),
        name: name.to_owned(),
        state,
        took: None,
        cost_usd: None,
        reported: None,
        report: None,
    }
}

fn ended(n: u8, name: &str) -> Ending {
    end(n, name, State::TurnEnded)
}

fn failed(n: u8, name: &str) -> Ending {
    end(n, name, State::Failed(Failure::ApiError))
}

const FREE: Holds = Holds {
    off: false,
    busy: false,
    persons_queued: false,
    request: false,
    paused: false,
    typed_ago: None,
};

#[test]
fn rules_parse_by_their_names_only() {
    for rule in Rule::EVERY {
        assert_eq!(Rule::parse(rule.name()), Some(rule));
    }
    assert_eq!(Rule::parse("End"), None);
    assert_eq!(Rule::parse(" end"), None);
    assert_eq!(Rule::parse(""), None);
    assert_eq!(Rule::DEFAULT, Rule::Failure);
}

#[test]
fn only_end_and_all_wake_on_a_good_end() {
    let waking: Vec<_> = (Rule::EVERY.into_iter())
        .filter(|rule| rule.wakes_on_a_good_end())
        .collect();
    assert_eq!(waking, [Rule::End, Rule::All]);
    // As the rules keep it: the default keeps no good end.
    let mut wakes = Wakes::default();
    assert_eq!(
        wakes.ended(ended(1, "a"), Rule::DEFAULT, false),
        Kept::Ignored
    );
    assert!(!wakes.due());
}

#[test]
fn end_wakes_on_every_end() {
    let mut wakes = Wakes::default();
    assert_eq!(wakes.ended(ended(1, "a"), Rule::End, false), Kept::Wakes);
    assert!(wakes.due());
    let mut wakes = Wakes::default();
    assert_eq!(wakes.ended(failed(1, "a"), Rule::End, false), Kept::Wakes);
}

#[test]
fn failure_wakes_only_on_a_failed_end() {
    let mut wakes = Wakes::default();
    assert_eq!(
        wakes.ended(ended(1, "a"), Rule::Failure, false),
        Kept::Ignored
    );
    assert!(wakes.is_empty() && !wakes.due(), "a good end is not kept");
    assert_eq!(
        wakes.ended(
            end(2, "b", State::Failed(Failure::ApiError)),
            Rule::Failure,
            false
        ),
        Kept::Wakes
    );
    let mut wakes = Wakes::default();
    let limit = State::Failed(Failure::UsageLimit(None));
    assert_eq!(
        wakes.ended(end(1, "a", limit), Rule::Failure, false),
        Kept::Wakes
    );
}

#[test]
fn quiet_is_listed_in_the_next_wake_and_none_is_not_kept() {
    let mut wakes = Wakes::default();
    assert_eq!(
        wakes.ended(ended(1, "quiet-one"), Rule::Quiet, false),
        Kept::Listed
    );
    assert_eq!(
        wakes.ended(ended(2, "gone"), Rule::None, false),
        Kept::Ignored
    );
    assert_eq!(wakes.len(), 1);
    assert_eq!(wakes.next(FREE, Instant::now()), Next::Nothing);
    assert_eq!(wakes.take(Instant::now()), None, "nothing wakes yet");
    wakes.ended(ended(3, "loud"), Rule::End, false);
    let notice = wakes.take(Instant::now()).expect("due");
    assert_eq!(notice.summary(), "quiet-one ended, loud ended");
    assert!(wakes.is_empty());
}

#[test]
fn all_waits_until_no_worker_with_it_still_works() {
    let mut wakes = Wakes::default();
    assert_eq!(wakes.ended(ended(1, "a"), Rule::All, true), Kept::Listed);
    assert_eq!(wakes.ended(ended(2, "b"), Rule::All, true), Kept::Listed);
    assert!(!wakes.due());
    assert_eq!(wakes.ended(ended(3, "c"), Rule::All, false), Kept::Wakes);
    let notice = wakes.take(Instant::now()).expect("due");
    assert_eq!(notice.summary(), "a ended, b ended, c ended");
}

#[test]
fn all_is_released_when_the_last_one_still_working_goes() {
    let mut wakes = Wakes::default();
    wakes.ended(ended(1, "a"), Rule::All, true);
    assert!(!wakes.due());
    wakes.all_changed(true);
    assert!(!wakes.due());
    wakes.all_changed(false);
    assert!(wakes.due());
}

#[test]
fn a_wake_for_another_reason_leaves_all_waiting() {
    let mut wakes = Wakes::default();
    wakes.ended(ended(1, "held"), Rule::All, true);
    wakes.ended(ended(2, "loud"), Rule::End, false);
    let notice = wakes.take(Instant::now()).expect("due");
    assert_eq!(notice.summary(), "loud ended");
    assert_eq!(wakes.len(), 1, "the barrier's end waits on");
    assert!(!wakes.due());
}

#[test]
fn a_workers_ends_join_into_its_latest() {
    let mut wakes = Wakes::default();
    wakes.ended(ended(1, "a"), Rule::End, false);
    wakes.ended(failed(1, "a"), Rule::End, false);
    assert_eq!(wakes.len(), 1);
    let notice = wakes.take(Instant::now()).expect("due");
    assert_eq!(notice.summary(), "a failed");
    assert!(
        notice.text().contains("the last of 2 ends this note tells"),
        "{}",
        notice.text()
    );
}

#[test]
fn a_quiet_end_then_a_waking_one_of_the_same_worker_wakes() {
    let mut wakes = Wakes::default();
    wakes.ended(ended(1, "a"), Rule::Quiet, false);
    assert!(!wakes.due());
    wakes.ended(failed(1, "a"), Rule::Failure, false);
    assert!(wakes.due());
}

/// By `failure` a wake tells failed ends alone: a good one before or after a failed one, of the
/// same worker or another, is not in it, and does not take the failed one's place.
#[test]
fn a_wake_for_a_failed_end_tells_no_good_one() {
    let mut wakes = Wakes::default();
    wakes.ended(ended(1, "a"), Rule::Failure, false);
    wakes.ended(failed(1, "a"), Rule::Failure, false);
    assert_eq!(
        wakes.ended(ended(1, "a"), Rule::Failure, false),
        Kept::Ignored
    );
    wakes.ended(ended(2, "b"), Rule::Failure, false);
    wakes.ended(ended(3, "c"), Rule::Quiet, false);
    let notice = wakes.take(Instant::now()).expect("due");
    assert_eq!(notice.summary(), "a failed, c ended");
    assert!(!notice.text().contains("ends this note"), "one end of each");
    assert!(wakes.is_empty());
}

#[test]
fn workers_past_the_most_are_counted() {
    let mut wakes = Wakes::default();
    for n in 0..=u8::try_from(MAX_WORKERS).expect("small") {
        wakes.ended(ended(n, &format!("w{n}")), Rule::Quiet, false);
    }
    assert_eq!(wakes.len(), MAX_WORKERS + 1);
    assert!(!wakes.due());
    wakes.ended(ended(200, "late"), Rule::End, false);
    assert!(wakes.due(), "a waking end past the most still wakes");
    let notice = wakes.take(Instant::now()).expect("due");
    assert!(!notice.is_empty());
    assert_eq!(notice.len(), MAX_WORKERS + 2);
    assert!(notice.text().ends_with("- and 2 more workers"));
}

#[test]
fn holds_are_judged_in_order() {
    let mut wakes = Wakes::default();
    wakes.ended(ended(1, "a"), Rule::End, false);
    let now = Instant::now();
    let all = Holds {
        off: true,
        busy: true,
        persons_queued: true,
        request: true,
        paused: true,
        typed_ago: Some(Duration::ZERO),
    };
    assert_eq!(wakes.next(all, now), Next::Wait(Why::Off));
    let h = Holds { off: false, ..all };
    assert_eq!(wakes.next(h, now), Next::Wait(Why::Busy));
    let h = Holds { busy: false, ..h };
    assert_eq!(wakes.next(h, now), Next::Wait(Why::PersonsQueued));
    let h = Holds {
        persons_queued: false,
        ..h
    };
    assert_eq!(wakes.next(h, now), Next::Wait(Why::Request));
    let h = Holds {
        request: false,
        ..h
    };
    assert_eq!(wakes.next(h, now), Next::Wait(Why::Paused));
    let h = Holds { paused: false, ..h };
    assert_eq!(wakes.next(h, now), Next::Wait(Why::Typing(TYPING_QUIET)));
    let h = Holds {
        typed_ago: Some(Duration::from_secs(15)),
        ..h
    };
    assert_eq!(
        wakes.next(h, now),
        Next::Wait(Why::Typing(Duration::from_secs(5)))
    );
    let h = Holds {
        typed_ago: Some(TYPING_QUIET),
        ..h
    };
    assert_eq!(wakes.next(h, now), Next::Go);
    assert_eq!(wakes.next(FREE, now), Next::Go);
}

#[test]
fn one_wake_a_minute() {
    let start = Instant::now();
    let mut wakes = Wakes::default();
    wakes.ended(ended(1, "a"), Rule::End, false);
    assert_eq!(wakes.next(FREE, start), Next::Go);
    wakes.take(start).expect("due");
    wakes.ended(ended(2, "b"), Rule::End, false);
    let later = start + Duration::from_secs(45);
    assert_eq!(
        wakes.next(FREE, later),
        Next::Wait(Why::Minute(Duration::from_secs(15)))
    );
    assert_eq!(wakes.next(FREE, start + MINUTE), Next::Go);
}

#[test]
fn at_most_twenty_an_hour() {
    let start = Instant::now();
    let mut wakes = Wakes::default();
    let mut at = start;
    for n in 0..u8::try_from(IN_AN_HOUR).expect("small") {
        wakes.ended(ended(n, "a"), Rule::End, false);
        assert_eq!(wakes.next(FREE, at), Next::Go, "wake {n}");
        wakes.take(at).expect("due");
        at += MINUTE;
    }
    wakes.ended(ended(99, "late"), Rule::End, false);
    // The 20th went at start + 19 min; the first leaves the hour at start + 60 min.
    assert_eq!(
        wakes.next(FREE, at),
        Next::Wait(Why::Hour(HOUR - Duration::from_secs(20 * 60)))
    );
    assert_eq!(wakes.next(FREE, start + HOUR), Next::Go);
}

#[test]
fn take_is_nothing_when_nothing_wakes() {
    let mut wakes = Wakes::default();
    assert_eq!(wakes.take(Instant::now()), None);
    wakes.ended(ended(1, "a"), Rule::Quiet, false);
    assert_eq!(wakes.take(Instant::now()), None);
    assert_eq!(wakes.len(), 1, "a quiet end is still kept");
}

#[test]
fn dropping_clears_everything_waiting() {
    let mut wakes = Wakes::default();
    wakes.ended(ended(1, "a"), Rule::End, false);
    wakes.ended(ended(2, "b"), Rule::All, true);
    assert_eq!(wakes.drop_waiting(), 2);
    assert!(wakes.is_empty());
    assert!(!wakes.due());
    assert_eq!(wakes.next(FREE, Instant::now()), Next::Nothing);
}

/// A worker's end waits, listed or waking, until the wake takes it or the person drops it.
#[test]
fn a_workers_end_waits_until_it_goes_or_is_dropped() {
    let now = Instant::now();
    let mut wakes = Wakes::default();
    assert!(!wakes.waits_for(&id(1)));
    wakes.ended(ended(1, "a"), Rule::Quiet, false);
    assert!(wakes.waits_for(&id(1)) && !wakes.waits_for(&id(2)));
    wakes.ended(ended(2, "b"), Rule::End, false);
    assert!(wakes.take(now).is_some());
    assert!(!wakes.waits_for(&id(1)) && !wakes.waits_for(&id(2)));
    wakes.ended(ended(1, "a"), Rule::End, false);
    assert!(wakes.waits_for(&id(1)));
    wakes.drop_waiting();
    assert!(!wakes.waits_for(&id(1)));
}

#[test]
fn it_says_whose_ends_it_holds() {
    let mut wakes = Wakes::default();
    wakes.ended(ended(1, "a"), Rule::Quiet, false);
    wakes.ended(ended(2, "b"), Rule::None, false);
    assert!(wakes.holds(&id(1)));
    assert!(!wakes.holds(&id(2)), "a `none` end is not kept");
    wakes.ended(ended(3, "c"), Rule::End, false);
    wakes.take(Instant::now()).expect("due");
    assert!(!wakes.holds(&id(1)));
}

#[test]
fn the_summary_names_what_waits() {
    let mut wakes = Wakes::default();
    wakes.ended(ended(1, "fix-login"), Rule::End, false);
    wakes.ended(failed(2, "docs-pass"), Rule::End, false);
    wakes.ended(ended(3, "tidy"), Rule::End, false);
    assert_eq!(
        wakes.summary(),
        "fix-login ended, docs-pass failed, tidy ended"
    );
}

fn left(n: u8, name: &str, report: u64) -> Ending {
    Ending {
        report: Some(report),
        ..ended(n, name)
    }
}

/// ADR 0352, section 6: a new report wakes under `failure` too; `quiet` lists it, and `none` says nothing.
#[test]
fn a_turn_that_left_a_report_wakes_by_each_rule_but_quiet_and_none() {
    let came = |rule: Rule| Wakes::default().ended(left(1, "fix-login", 2), rule, false);
    for rule in Rule::EVERY {
        assert_eq!(rule.wakes_on_a_report(), came(rule) == Kept::Wakes);
    }
    assert_eq!(came(Rule::Quiet), Kept::Listed);
    assert_eq!(came(Rule::None), Kept::Ignored);
    let mut wakes = Wakes::default();
    let all = wakes.ended(left(1, "fix-login", 2), Rule::All, true);
    assert_eq!(all, Kept::Listed, "it waits for the others of `all`");
}

/// The next end of the same worker, with no new report, does not hide the one that waits to be told.
#[test]
fn a_report_that_waits_stays_with_the_workers_later_end() {
    let mut wakes = Wakes::default();
    wakes.ended(left(1, "fix-login", 2), Rule::Failure, false);
    wakes.ended(failed(1, "fix-login"), Rule::Failure, false);
    let note = wakes.take(Instant::now()).unwrap().text();
    assert!(note.contains("failed"), "{note}");
    assert!(note.contains("it left report 2"), "{note}");
}

/// A turn the person ended wakes no one: its report goes with the next wake, and an end that waits stays as it was.
#[test]
fn a_report_of_a_turn_the_person_ended_is_listed_and_wakes_no_one() {
    let mut wakes = Wakes::default();
    wakes.listed(left(1, "fix-login", 2));
    assert!(!wakes.due());
    assert_eq!(wakes.len(), 1);
    wakes.ended(failed(2, "docs-pass"), Rule::Failure, false);
    wakes.listed(left(2, "docs-pass", 5));
    let note = wakes.take(Instant::now()).unwrap().text();
    assert!(
        note.contains("fix-login: turn ended; it left report 2"),
        "{note}"
    );
    assert!(note.contains("docs-pass: failed"), "{note}");
    assert!(note.contains("it left report 5"), "{note}");
}

/// A worker past the most is only counted in the note, which gives no number: its report waits for a later end.
#[test]
fn a_report_of_a_worker_past_the_most_is_told_by_a_later_end() {
    let most = u8::try_from(MAX_WORKERS).expect("small");
    let late = most + 1;
    for of_the_person in [false, true] {
        let mut wakes = Wakes::default();
        let end = |wakes: &mut Wakes| match of_the_person {
            true => wakes.listed(left(late, "late", 2)),
            false => _ = wakes.ended(left(late, "late", 2), Rule::Failure, false),
        };
        for n in 0..most {
            wakes.ended(failed(n, &format!("w{n}")), Rule::Failure, false);
        }
        end(&mut wakes);
        assert!(!wakes.tells(&id(late), 2));
        assert!(
            !wakes
                .take(Instant::now())
                .unwrap()
                .text()
                .contains("report 2")
        );
        end(&mut wakes);
        assert!(wakes.tells(&id(late), 2));
    }
}

#[test]
fn only_the_report_that_the_note_names_is_told() {
    let mut wakes = Wakes::default();
    wakes.ended(left(1, "fix-login", 2), Rule::Failure, false);
    // The rule was changed meanwhile: the older report is told, the newer is not.
    wakes.ended(left(1, "fix-login", 3), Rule::None, false);
    assert!(wakes.tells(&id(1), 2));
    assert!(!wakes.tells(&id(1), 3));
}

/// It is told with the next wake, once, the last to each worker, and wakes no one by itself (ADR 0370).
#[test]
fn a_message_not_sent_is_told_with_the_next_wake() {
    let lost = |outcome| LostLetter {
        worker: id(1),
        name: "fix-login".into(),
        outcome,
    };
    let now = Instant::now();
    let mut wakes = Wakes::default();
    wakes.letter_lost(lost(Outcome::NotSent));
    wakes.letter_lost(lost(Outcome::Dropped));
    assert_eq!(wakes.next(FREE, now), Next::Nothing);
    assert!(wakes.is_empty(), "no row says that a wake waits");
    wakes.ended(ended(2, "docs-pass"), Rule::End, false);
    let notice = wakes.take(now).expect("due");
    let said = "fix-login: your message to it was not sent: the person dropped it";
    let end = "docs-pass: turn ended";
    assert!(notice.text().ends_with(&format!("\n- {end}\n- {said}")));
    assert!(notice.line().as_str().ends_with(&format!(" {end}; {said}")));
    wakes.ended(ended(2, "docs-pass"), Rule::End, false);
    let next = wakes.take(now).expect("due");
    assert!(!next.text().contains("your message"), "told once");
}
