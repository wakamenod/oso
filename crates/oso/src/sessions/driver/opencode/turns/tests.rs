//! Tests of the turns that opencode starts itself, in the orders oso can hear of them.
//!
//! Must not depend on: opencode or a clock that runs; `at` gives each instant.

use std::time::{Duration, Instant};

use super::{Do, How, LINGER, SETTLE, Seen, Turns, UNANSWERED, refused_for_a_turn};

const TICK: Duration = Duration::from_millis(1);
const IDLE: Seen = Seen {
    prompted: false,
    runs: false,
    others: false,
};
const RUNS: Seen = Seen { runs: true, ..IDLE };
const PROMPTED: Seen = Seen {
    prompted: true,
    ..RUNS
};

#[test]
fn a_turn_of_its_own_begins_and_ends_once_its_last_text_came() {
    let (mut turns, at) = (Turns::default(), Instant::now());
    assert_eq!(turns.started(false), [Do::Began]);
    assert!(turns.by_plugin(false));
    assert!(!turns.by_plugin(true), "never with a prompt open");
    assert_eq!(turns.started(false), [], "said twice");
    assert_eq!(turns.due(RUNS, at), None);
    assert_eq!(turns.deadline(), None);

    turns.ended(How::Succeeded, false, at);
    assert!(!turns.by_plugin(false), "nothing is left to interrupt");
    turns.heard(at + SETTLE / 2);
    assert_eq!(turns.due(IDLE, at + SETTLE), None, "its text still came");
    let by = at + SETTLE / 2 + SETTLE;
    assert_eq!(turns.deadline(), Some(by));
    assert!(turns.goes_on());
    assert_eq!(turns.due(IDLE, by), Some(Do::Ended(How::Succeeded)));
    assert_eq!(turns.due(IDLE, by + LINGER), None);
    assert!(!turns.goes_on());
}

#[test]
fn a_prompts_turn_is_none_of_its_own() {
    let (mut turns, at) = (Turns::default(), Instant::now());
    assert_eq!(
        turns.due(
            Seen {
                runs: false,
                ..PROMPTED
            },
            at
        ),
        None
    );
    assert_eq!(turns.started(true), []);
    assert_eq!(turns.due(PROMPTED, at), None);
    assert!(!turns.by_plugin(true));
    // The answer first, then the plugin's word.
    assert_eq!(turns.due(RUNS, at), None);
    assert_eq!(turns.due(RUNS, at + LINGER - TICK), None);
    turns.ended(How::Succeeded, false, at + LINGER - TICK);
    assert_eq!(turns.due(IDLE, at + LINGER), None);
    assert_eq!(turns.deadline(), None);
    // The plugin's word first, then the answer.
    assert_eq!(turns.started(true), []);
    turns.ended(How::Succeeded, true, at);
    assert_eq!(turns.due(IDLE, at + TICK), None);
    assert_eq!(turns.deadline(), None);
}

#[test]
fn one_that_goes_on_after_its_answer_is_its_own() {
    let (mut turns, at) = (Turns::default(), Instant::now());
    assert_eq!(turns.due(RUNS, at), None);
    assert_eq!(turns.deadline(), Some(at + LINGER));
    assert!(turns.goes_on());
    assert_eq!(turns.due(RUNS, at + LINGER), Some(Do::Began));
    // One that begins anew is so at once.
    let mut turns = Turns::default();
    assert_eq!(turns.due(RUNS, at), None);
    turns.ended(How::Succeeded, false, at + TICK);
    assert_eq!(turns.started(false), [Do::Began]);
}

#[test]
fn one_that_begins_before_the_last_settled_ends_that_first() {
    let (mut turns, at) = (Turns::default(), Instant::now());
    let _ = turns.started(false);
    turns.ended(How::Unsaid, false, at);
    turns.said(How::Failed);
    assert_eq!(turns.started(false), [Do::Ended(How::Failed), Do::Began]);
    // A prompt's turn takes over from one whose end was never heard.
    assert_eq!(turns.started(true), [Do::Ended(How::Unsaid)]);
    assert_eq!(turns.due(PROMPTED, at), None);
}

#[test]
fn a_prompt_with_no_answer_is_freed_once() {
    let (mut turns, at) = (Turns::default(), Instant::now());
    assert_eq!(turns.started(true), []);
    turns.ended(How::Interrupted, true, at);
    let waits = Seen {
        prompted: true,
        ..IDLE
    };
    assert_eq!(turns.due(waits, at + UNANSWERED - TICK), None);
    assert_eq!(turns.deadline(), Some(at + UNANSWERED));
    let freed = Some(Do::Free(How::Interrupted));
    assert_eq!(turns.due(waits, at + UNANSWERED), freed);
    assert_eq!(turns.due(waits, at + 2 * UNANSWERED), None);
    // One whose turn runs again is not.
    turns.ended(How::Succeeded, true, at);
    assert_eq!(turns.started(true), []);
    assert_eq!(turns.due(PROMPTED, at + UNANSWERED), None);
}

/// A subagent that outlives its parent's turn, and then has the parent go on.
#[test]
fn the_session_goes_on_while_another_runs_and_a_moment_after() {
    let (mut turns, at) = (Turns::default(), Instant::now());
    let child = Seen {
        others: true,
        ..IDLE
    };
    assert_eq!(turns.due(child, at), None);
    assert!(turns.goes_on());
    assert_eq!(turns.due(IDLE, at), None);
    assert_eq!(turns.deadline(), Some(at + LINGER));
    assert!(turns.goes_on(), "it may start a turn now");
    assert_eq!(turns.due(IDLE, at + LINGER), None);
    assert!(!turns.goes_on());
}

/// An end with no start, as of a turn that began while no plugin listened.
#[test]
fn an_end_with_no_start_is_nothing() {
    let (mut turns, at) = (Turns::default(), Instant::now());
    turns.ended(How::Succeeded, false, at);
    turns.said(How::Failed);
    assert_eq!(turns.due(IDLE, at + LINGER), None);
    assert!(!turns.goes_on());
}

/// A turn of its own that ran as the oso before went, and that the plugin does not name any more.
#[test]
fn a_turn_that_ended_with_no_oso_there_ends() {
    let (mut turns, at) = (Turns::taken_over(true), Instant::now());
    assert!(turns.by_plugin(false), "until the plugin comes");
    assert_eq!(turns.started(false), [], "it still runs");
    turns.ended(How::Unsaid, false, at);
    assert_eq!(turns.due(IDLE, at + SETTLE), Some(Do::Ended(How::Unsaid)));
    // A prompt whose turn is over, but whose answer never came, is freed.
    let mut turns = Turns::taken_over(false);
    turns.ended(How::Unsaid, true, at);
    let unanswered = Seen {
        prompted: true,
        ..IDLE
    };
    let due = turns.due(unanswered, at + UNANSWERED);
    assert_eq!(due, Some(Do::Free(How::Unsaid)));
}

/// opencode 2.6.7's own words, as it refused a prompt sent into a turn (ADR 0370, "Measured").
#[test]
fn a_prompt_refused_because_a_turn_runs_is_told_from_a_turn_that_failed() {
    use crate::sessions::driver::event::turn::{Fault, How};
    let failed = |why: Option<&str>| How::Failed {
        kind: Fault::Other("-32603".into()),
        why: why.map(Into::into),
    };
    let refused = "Internal error: Session already has an active ACP prompt: ses_0123456789";
    assert!(refused_for_a_turn(&failed(Some(refused))));
    for other in [Some("Internal error: no such model"), None] {
        assert!(!refused_for_a_turn(&failed(other)));
    }
    assert!(!refused_for_a_turn(&How::Interrupted));
}

/// A time that came is over once the turns were looked at, whatever is known then: the loop that waits for it
/// would never rest otherwise. Every order of four things that can be heard or seen, and every look after it.
#[test]
fn no_time_that_came_stays() {
    let seen = [false, true].into_iter().flat_map(|prompted| {
        let of = move |(runs, others)| Seen {
            prompted,
            runs,
            others,
        };
        [(false, false), (false, true), (true, false), (true, true)].map(of)
    });
    let seen: Vec<Seen> = seen.collect();
    // The first four are heard, the others are looks.
    let (heard, all) = (4, 4 + seen.len());
    let mut waited = 0;
    for order in 0..all.pow(4) {
        let mut turns = Turns::default();
        let mut now = Instant::now();
        for step in 0..4 {
            now += SETTLE;
            match order / all.pow(step) % all {
                0 => drop(turns.started(true)),
                1 => drop(turns.started(false)),
                2 => turns.ended(How::Succeeded, true, now),
                3 => turns.ended(How::Succeeded, false, now),
                look => drop(turns.due(seen[look - heard], now)),
            }
        }
        let Some(by) = turns.deadline() else {
            continue;
        };
        waited += 1;
        for seen in &seen {
            let mut turns = Turns {
                state: turns.state,
                others: turns.others,
            };
            let _ = turns.due(*seen, by);
            assert!(
                turns.deadline().is_none_or(|next| next > by),
                "{order} {seen:?}"
            );
        }
    }
    assert!(waited > 1_000, "{waited}");
}
