//! When a session's state is told about: the delay, what cancels it, the merge, the toggles
//! and the blink, with made-up instants.
//!
//! Must not depend on: `app` or `dispatch`; these tests drive the sessions' own
//! parts, with no window and no clock.

use std::time::{Duration, Instant};

use oso_platform::notify::Kind;

use super::{AGAIN, Attention, BLINK_PHASE, BLINKS, DELAY, MERGE, Seen, SignBlink, Toggles};
use crate::sessions::state::{Reason, State};

const FAILED: State = State::Failed;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// Every session in `state`, unwatched.
fn still(state: State) -> impl Fn(u64) -> Option<Seen> {
    move |_| {
        Some(Seen {
            state,
            watched: false,
        })
    }
}

#[test]
fn a_state_that_holds_for_its_delay_is_told_once() {
    let t = Instant::now();
    let mut a = Attention::new(Toggles::default());
    a.changed(1, "fix-tests", FAILED, false, false, t);
    assert_eq!(
        a.due(),
        Some(t + BLINK_PHASE),
        "the blink's first phase ends"
    );
    assert_eq!(a.tick(t + ms(999), still(FAILED)), None);
    let notice = a.tick(t + DELAY, still(FAILED)).expect("due");
    assert_eq!(notice.kind, Kind::Failed);
    assert_eq!(notice.text, "fix-tests failed");
    assert_eq!(a.tick(t + DELAY * 5, still(FAILED)), None, "told once");
}

#[test]
fn a_state_that_moved_on_or_was_watched_is_not_told() {
    let t = Instant::now();
    let mut a = Attention::new(Toggles::default());
    a.changed(1, "a", FAILED, false, false, t);
    a.changed(1, "a", State::Working, false, false, t + ms(500));
    assert_eq!(
        a.tick(t + DELAY, still(FAILED)),
        None,
        "changed back in time"
    );
    a.changed(2, "b", State::Done, true, true, t);
    assert_eq!(a.tick(t + DELAY, still(State::Done)), None, "watched");
    a.changed(3, "c", State::Done, false, false, t);
    let watched = |_| {
        Some(Seen {
            state: State::Done,
            watched: true,
        })
    };
    assert_eq!(a.tick(t + DELAY, watched), None, "looked at meanwhile");
    a.changed(4, "d", State::Done, false, false, t);
    assert_eq!(a.tick(t + DELAY, |_| None), None, "gone");
    a.changed(5, "e", State::Done, false, false, t);
    a.forget(5);
    assert_eq!(a.tick(t + DELAY, still(State::Done)), None, "forgotten");
}

#[test]
fn shown_in_an_unfocused_or_unselected_window_is_still_told() {
    let t = Instant::now();
    let mut a = Attention::new(Toggles::default());
    a.changed(1, "a", State::Done, true, false, t);
    let notice = a.tick(t + DELAY, still(State::Done)).unwrap();
    assert_eq!(notice.text, "a is done");
    assert!(!a.dark(t), "a shown session does not blink");
}

#[test]
fn states_due_within_two_seconds_are_told_as_one() {
    let t = Instant::now();
    let mut a = Attention::new(Toggles::default());
    // Shown in a window not selected: told, with no blink to wait for.
    for key in 1..=3 {
        a.changed(key, "x", FAILED, true, false, t);
    }
    a.changed(4, "y", State::Done, true, false, t);
    let mixed = |key| {
        Some(Seen {
            state: if key == 4 { State::Done } else { FAILED },
            watched: false,
        })
    };
    let notice = a.tick(t + DELAY, mixed).unwrap();
    assert_eq!(notice.kind, Kind::Failed, "the most urgent");
    assert_eq!(notice.text, "3 sessions failed, 1 is done");
    // One more, due within the merge window: held until it ends.
    a.changed(5, "z", State::Done, false, false, t + ms(500));
    assert_eq!(a.tick(t + ms(1500), still(State::Done)), None);
    assert_eq!(a.due(), Some(t + DELAY + MERGE));
    a.changed(6, "w", State::Done, false, false, t + ms(1000));
    assert_eq!(a.tick(t + ms(2000), still(State::Done)), None);
    let notice = a.tick(t + DELAY + MERGE, still(State::Done)).unwrap();
    assert_eq!(
        (notice.kind, notice.text.as_str()),
        (Kind::Done, "2 sessions are done")
    );
    assert_eq!(a.due(), None, "nothing waits");
}

#[test]
fn toggles_choose_the_kinds_told() {
    let t = Instant::now();
    let mut a = Attention::new(Toggles::default());
    a.changed(1, "r", State::ReadyForReview, false, false, t);
    assert_eq!(a.tick(t + DELAY, still(State::ReadyForReview)), None);
    a.set_toggles(Toggles {
        failed: false,
        ready_for_review: true,
        ..Toggles::default()
    });
    a.changed(2, "q", FAILED, false, false, t);
    a.changed(1, "r", State::ReadyForReview, false, false, t);
    let notice = a.tick(t + DELAY, still(State::ReadyForReview)).unwrap();
    assert_eq!(notice.text, "r is ready for review");
    for state in [State::Working, State::Idle, State::Stopped] {
        a.changed(3, "s", state, false, false, t + MERGE * 2);
        assert_eq!(a.tick(t + MERGE * 3, still(state)), None, "{state}");
    }
}

#[test]
fn an_unshown_session_that_needs_input_or_failed_blinks_three_times() {
    let t = Instant::now();
    let mut a = Attention::new(Toggles {
        needs_input: false,
        failed: false,
        ..Toggles::default()
    });
    a.changed(1, "a", State::Done, false, false, t);
    assert!(!a.dark(t), "done does not blink");
    a.changed(1, "a", State::Failed, false, false, t);
    assert!(a.dark(t + ms(1)) && !a.dark(t + BLINK_PHASE + ms(1)));
    let mut phases = Vec::new();
    while let Some(due) = a.due() {
        phases.push((due - t, a.dark(due)));
        a.tick(due, still(State::Failed));
    }
    let expected: Vec<(Duration, bool)> = (1..=2 * BLINKS)
        .map(|phase| (BLINK_PHASE * phase, phase % 2 == 0 && phase < 2 * BLINKS))
        .collect();
    assert_eq!(phases, expected, "dark, lit, three times, then nothing");
    assert!(!a.dark(t + ms(1)), "it stays lit");
}

/// What waits for the person is told as `unanswered` says: it blinks here, and no more.
#[test]
fn what_waits_blinks_and_is_not_told_here() {
    let t = Instant::now();
    let mut a = Attention::new(Toggles::default());
    let asks = State::NeedsInput(Reason::Permission);
    a.changed(1, "a", asks, false, false, t);
    assert!(a.dark(t));
    assert_eq!(a.tick(t + DELAY * 5, still(asks)), None);
    // Told there, another state's notice waits its turn, with no timer before it.
    a.changed(2, "b", State::Done, true, false, t + DELAY * 9);
    a.hold(t + DELAY * 10);
    assert_eq!(a.tick(t + DELAY * 10, still(State::Done)), None);
    assert_eq!(a.due(), Some(t + DELAY * 10 + MERGE));
    let notice = a.tick(t + DELAY * 10 + MERGE, still(State::Done)).unwrap();
    assert_eq!(notice.text, "b is done");
}

/// The phases of `blink` from `from`, dark or lit, each [`BLINK_PHASE`] long, ticked as the
/// loop does at each instant it is due.
fn phases(blink: &mut SignBlink, from: Instant, count: u32) -> Vec<bool> {
    (0..count)
        .map(|phase| {
            let at = from + BLINK_PHASE * phase;
            blink.tick(at);
            blink.dark(at)
        })
        .collect()
}

#[test]
fn what_comes_to_wait_blinks_the_sign_then_again_while_it_waits() {
    let t = Instant::now();
    let mut b = SignBlink::default();
    b.note(0, true, t);
    assert_eq!(b.due(), None, "nothing waits: no timer");
    b.note(1, true, t);
    let blinked = [true, false].repeat(BLINKS as usize);
    assert_eq!(phases(&mut b, t, 2 * BLINKS), blinked);
    let lit = t + BLINK_PHASE * (2 * BLINKS);
    b.tick(lit);
    assert!(!b.dark(lit));
    assert_eq!(
        b.due(),
        Some(t + AGAIN),
        "the next blink, and nothing before it"
    );
    b.note(1, true, t + ms(4000));
    assert!(!b.dark(t + ms(4000)), "the same one: no new blink");
    assert_eq!(phases(&mut b, t + AGAIN, 2 * BLINKS), blinked, "again");
    b.note(2, true, t + ms(8000));
    assert!(b.dark(t + ms(8000)), "one more blinks at once");
}

#[test]
fn the_mark_stops_blinking_once_nothing_waits() {
    let t = Instant::now();
    let mut b = SignBlink::default();
    b.note(1, true, t);
    assert!(b.dark(t));
    b.note(0, true, t + ms(100));
    assert!(!b.dark(t + ms(100)));
    assert_eq!(b.due(), None);
    b.note(1, true, t + ms(200));
    assert!(b.dark(t + ms(200)), "one put back to wait blinks again");
}

#[test]
fn the_mark_is_held_while_oso_is_not_focused_and_blinks_as_it_is() {
    let t = Instant::now();
    let mut b = SignBlink::default();
    b.note(1, false, t);
    assert!(!b.dark(t));
    assert_eq!(b.due(), None, "no timer while not focused");
    b.note(2, false, t + ms(100));
    assert_eq!(b.due(), None, "one more question changes nothing");
    b.note(2, true, t + ms(7000));
    assert!(b.dark(t + ms(7000)), "focus brings a blink at once");
    b.note(2, false, t + ms(7100));
    assert!(!b.dark(t + ms(7100)), "and losing it stops it");
    assert_eq!(b.due(), None);
}

/// oso's words and the system's sign are told apart: one turned off keeps the other.
#[test]
fn words_and_the_systems_sign_are_each_told_without_the_other() {
    for (words, system) in [(true, true), (true, false), (false, true), (false, false)] {
        let t = Instant::now();
        let mut a = Attention::new(Toggles {
            words,
            system,
            ..Toggles::default()
        });
        a.changed(1, "a", FAILED, true, false, t);
        let notice = a.tick(t + DELAY, still(FAILED)).expect("due either way");
        let (said, kind) = a.ways(notice);
        assert_eq!(said.as_deref(), words.then_some("a failed"));
        assert_eq!(kind, system.then_some(Kind::Failed));
    }
}

/// A failed turn is told, and blinks, as a session that failed, under the same toggle.
#[test]
fn a_failed_turn_is_told_as_a_failed_session() {
    let t = Instant::now();
    let mut a = Attention::new(Toggles::default());
    a.changed(1, "a", State::TurnFailed, false, false, t);
    assert!(a.dark(t), "it blinks");
    let notice = a.tick(t + DELAY, still(State::TurnFailed)).unwrap();
    assert_eq!(
        (notice.kind, notice.text.as_str()),
        (Kind::Failed, "a failed")
    );
    let mut off = Attention::new(Toggles {
        failed: false,
        ..Toggles::default()
    });
    off.changed(1, "a", State::TurnFailed, false, false, t);
    assert_eq!(off.tick(t + DELAY, still(State::TurnFailed)), None);
}
