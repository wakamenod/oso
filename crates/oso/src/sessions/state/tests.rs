//! The tracker's transitions, with instants made up for each step.
//!
//! Must not depend on: `app` or `dispatch`; these tests drive the sessions' own
//! parts, with no window and no terminal.

use std::time::{Duration, Instant};

use super::{
    Begun, CONFIRM_AT_MOST, CONFIRM_EVERY, Change, Exit, GRACE, Reason, STARTUP_WAIT, State,
    Target, Tracker,
};

const IDLE: Target = Target::Idle { visible: false };
const SIGN: Target = Target::Idle { visible: true };
const PERMISSION: Target = Target::NeedsInput(Reason::Permission);

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// A tracker past its grace period, working since `at`.
fn working(start: Instant) -> (Tracker, Instant) {
    let mut tracker = Tracker::new(start);
    let at = start + GRACE;
    tracker.verdict(Target::Working, at).unwrap();
    (tracker, at)
}

fn state(change: Option<Change>) -> Option<State> {
    change.map(|change| change.state)
}

#[test]
fn a_session_starts_idle_and_only_a_dialog_moves_it_in_its_grace_period() {
    let start = Instant::now();
    let mut tracker = Tracker::new(start);
    assert_eq!(tracker.state(), State::Idle);
    assert_eq!(tracker.due(), None, "no timer for a start");
    assert_eq!(tracker.verdict(Target::Working, start + ms(500)), None);
    assert_eq!(
        tracker.due(),
        Some(start + GRACE),
        "judged again when the grace period ends"
    );
    let change = tracker.verdict(PERMISSION, start + ms(900)).unwrap();
    assert_eq!(change.state, State::NeedsInput(Reason::Permission));
    assert!(!change.turn_ended, "a start is no turn");
    assert_eq!(tracker.due(), None);
    assert_eq!(
        tracker.verdict(SIGN, start + ms(1000)),
        None,
        "still in grace"
    );
    assert_eq!(
        state(tracker.verdict(SIGN, start + GRACE)),
        Some(State::Idle),
        "a dialog answered is not done"
    );
}

/// A session that starts idle and stays so, as one carried over a restart at its prompt does,
/// is told idle once its grace is over: nothing else would say it was judged.
#[test]
fn an_idle_start_is_told_once_its_grace_is_over_and_a_hold_tells_nothing() {
    let start = Instant::now();
    let mut tracker = Tracker::new(start);
    assert_eq!(tracker.verdict(IDLE, start + ms(500)), None, "in grace");
    assert_eq!(tracker.due(), Some(start + GRACE));
    let change = tracker.verdict(IDLE, start + GRACE).unwrap();
    assert_eq!(change.state, State::Idle);
    assert_eq!(change.since, start, "idle since the start");
    assert!(!change.turn_ended, "a start is no turn");
    assert_eq!(tracker.due(), None);
    assert_eq!(
        tracker.verdict(SIGN, start + GRACE + ms(100)),
        None,
        "told once"
    );

    // A full-screen view holds a state not known yet: still nothing told.
    let mut held = Tracker::new(start);
    assert_eq!(held.verdict(Target::Hold, start + GRACE), None);
    assert_eq!(state(held.verdict(SIGN, start + GRACE)), Some(State::Idle));

    // A start that went to work first tells that, and idle later only as a change.
    let (mut worked, at) = working(start);
    assert_eq!(state(worked.verdict(SIGN, at + ms(10))), Some(State::Done));
}

#[test]
fn a_visible_idle_sign_ends_a_turn_at_once() {
    let start = Instant::now();
    let (mut tracker, at) = working(start);
    let change = tracker.verdict(SIGN, at + ms(10)).unwrap();
    assert_eq!(change.state, State::Done);
    assert!(change.turn_ended);
    assert_eq!(change.since, at + ms(10));
    assert_eq!(tracker.since(), at + ms(10));
}

#[test]
fn idle_without_a_sign_needs_three_verdicts_a_tenth_of_a_second_apart() {
    let start = Instant::now();
    let (mut tracker, at) = working(start);
    assert_eq!(tracker.verdict(IDLE, at), None);
    assert_eq!(tracker.due(), Some(at + CONFIRM_EVERY));
    assert_eq!(
        tracker.verdict(IDLE, at + ms(50)),
        None,
        "too soon to count"
    );
    assert_eq!(tracker.confirming(), Some(1));
    assert_eq!(tracker.verdict(IDLE, at + ms(100)), None);
    assert_eq!(tracker.confirming(), Some(2));
    let change = tracker.verdict(IDLE, at + ms(200)).unwrap();
    assert_eq!(change.state, State::Done);
    assert!(change.turn_ended);
    assert_eq!(tracker.due(), None);
}

#[test]
fn work_seen_again_cancels_the_confirmation() {
    let start = Instant::now();
    let (mut tracker, at) = working(start);
    tracker.verdict(IDLE, at);
    tracker.verdict(IDLE, at + ms(100));
    assert_eq!(tracker.verdict(Target::Working, at + ms(150)), None);
    assert_eq!(tracker.confirming(), None);
    assert_eq!(
        tracker.verdict(IDLE, at + ms(200)),
        None,
        "counts from one again"
    );
    assert_eq!(tracker.confirming(), Some(1));
}

#[test]
fn a_slow_confirmation_ends_by_the_cap() {
    let start = Instant::now();
    let (mut tracker, at) = working(start);
    tracker.verdict(IDLE, at);
    assert_eq!(tracker.verdict(IDLE, at + ms(650)), None);
    assert_eq!(
        state(tracker.verdict(IDLE, at + CONFIRM_AT_MOST)),
        Some(State::Done)
    );
}

#[test]
fn a_dialog_during_a_turn_ends_it_at_once_and_a_hold_keeps_the_state() {
    let start = Instant::now();
    let (mut tracker, at) = working(start);
    assert_eq!(tracker.verdict(Target::Hold, at + ms(10)), None);
    assert_eq!(tracker.state(), State::Working);
    let change = tracker.verdict(PERMISSION, at + ms(20)).unwrap();
    assert!(change.turn_ended, "ADR 0121: working to needs input");
    assert_eq!(
        state(tracker.verdict(Target::Working, at + ms(30))),
        Some(State::Working)
    );
    tracker.verdict(IDLE, at + ms(40));
    assert_eq!(tracker.verdict(Target::Hold, at + ms(50)), None);
    assert_eq!(
        tracker.confirming(),
        None,
        "a full-screen view stops the count"
    );
}

#[test]
fn done_becomes_idle_once_seen_and_idle_again_is_no_change() {
    let start = Instant::now();
    let (mut tracker, at) = working(start);
    tracker.verdict(SIGN, at);
    assert_eq!(tracker.verdict(SIGN, at + ms(500)), None);
    assert_eq!(tracker.verdict(IDLE, at + ms(600)), None);
    assert_eq!(state(tracker.seen(at + ms(700))), Some(State::Idle));
    assert_eq!(tracker.seen(at + ms(800)), None);
}

#[test]
fn changes_after_a_turn_wait_for_a_review() {
    let start = Instant::now();
    let (mut tracker, at) = working(start);
    tracker.verdict(SIGN, at);
    assert_eq!(tracker.changes(false, at), None);
    assert_eq!(
        state(tracker.changes(true, at + ms(5))),
        Some(State::ReadyForReview)
    );
    assert_eq!(
        tracker.seen(at + ms(10)),
        None,
        "seeing it is not reviewing it"
    );
    assert_eq!(state(tracker.review_opened(at + ms(20))), Some(State::Idle));
    tracker.verdict(Target::Working, at + ms(30));
    assert_eq!(
        tracker.changes(true, at + ms(40)),
        None,
        "a late answer while the next turn runs"
    );
}

#[test]
fn an_exit_ends_everything_after_it() {
    let start = Instant::now();
    let (mut tracker, at) = working(start);
    tracker.verdict(IDLE, at);
    assert_eq!(
        state(tracker.exited(Exit::Failed, at + ms(10))),
        Some(State::Failed)
    );
    assert_eq!(tracker.due(), None);
    assert_eq!(tracker.verdict(Target::Working, at + ms(20)), None);
    let mut stopped = Tracker::new(start);
    assert_eq!(
        state(stopped.exited(Exit::Stopped, start)),
        Some(State::Stopped)
    );
}

#[test]
fn a_state_names_its_reason() {
    assert_eq!(
        State::NeedsInput(Reason::Elicitation).to_string(),
        "needs input (elicitation)"
    );
}

#[test]
fn merged_work_needs_no_review() {
    let start = Instant::now();
    let (mut tracker, at) = working(start);
    tracker.verdict(SIGN, at);
    assert_eq!(
        tracker.work_merged(at, at + ms(5)),
        None,
        "only a session ready for review takes it"
    );
    assert_eq!(
        state(tracker.changes(true, at + ms(10))),
        Some(State::ReadyForReview)
    );
    assert_eq!(
        tracker.work_merged(at + ms(5), at + ms(15)),
        None,
        "a listing that read the worktree before the changes says nothing of them"
    );
    assert_eq!(
        state(tracker.work_merged(at + ms(12), at + ms(20))),
        Some(State::Idle)
    );
    assert_eq!(tracker.work_merged(at + ms(20), at + ms(30)), None);
    tracker.verdict(Target::Working, at + ms(40));
    assert_eq!(
        tracker.work_merged(at + ms(45), at + ms(50)),
        None,
        "a word that comes while the next turn runs"
    );
}

#[test]
fn a_streams_verdicts_count_at_once() {
    let start = Instant::now();
    let mut tracker = Tracker::stream(start);
    let change = tracker.verdict(Target::Working, start + ms(10)).unwrap();
    assert_eq!(change.state, State::Working);
    assert_eq!(tracker.due(), None, "no grace period to wait out");
    let change = tracker.verdict(SIGN, start + ms(20)).unwrap();
    assert!(change.turn_ended, "a turn's result ends it at once");
}

/// A stream's start tells idle once, from its start; a terminal's start waits for its screen.
#[test]
fn a_streams_start_tells_idle_once_and_a_terminals_does_not() {
    let start = Instant::now();
    let mut stream = Tracker::stream(start);
    let begun = stream.begun().unwrap();
    assert_eq!(
        (begun.state, begun.since, begun.turn_ended),
        (State::Idle, start, false)
    );
    assert_eq!(stream.begun(), None);
    // Its first result after the start tells nothing more.
    assert_eq!(stream.verdict(SIGN, start + ms(5)), None);
    let mut terminal = Tracker::new(start);
    assert_eq!(terminal.begun(), None);
}

/// A native session's process carried over `oso-restart` (ADR 0281): a turn under way since it
/// began in the instance before, or idle at once.
#[test]
fn a_carried_process_works_since_its_turn_began_or_is_idle() {
    let now = Instant::now() + ms(10_000);
    let mut tracker = Tracker::stream(now);
    let change = tracker.begun_as(Begun::Working(ms(4_000)), now).unwrap();
    assert_eq!(
        (change.state, change.since),
        (State::Working, now - ms(4_000))
    );
    let mut idle = Tracker::stream(now);
    assert_eq!(state(idle.begun_as(Begun::Idle, now)), Some(State::Idle));
}

/// One taken over done since its turn ended (ADR 0312): it is done since then, which is no turn's
/// end, until it is seen or a turn starts; never since a time to come.
#[test]
fn a_process_taken_over_done_is_done_since_its_turn_ended() {
    let now = Instant::now() + ms(10_000);
    let mut tracker = Tracker::stream(now);
    let change = tracker.begun_as(Begun::Done(now - ms(4_000)), now).unwrap();
    assert_eq!(
        (change.state, change.since, change.turn_ended),
        (State::Done, now - ms(4_000), false)
    );
    assert_eq!(tracker.begun(), None, "told once");
    assert_eq!(tracker.verdict(SIGN, now), None, "done still");
    assert_eq!(state(tracker.seen(now + ms(5))), Some(State::Idle));
    let mut later = Tracker::stream(now);
    let change = later.begun_as(Begun::Done(now + ms(9_000)), now).unwrap();
    assert_eq!(change.since, now);
}

/// A failed turn's end is a turn's end; the session runs on, and the failure goes once seen, or as
/// the next turn starts (ADR 0165, "A failed turn, as amended").
#[test]
fn a_failed_turn_is_failed_until_seen_or_the_next_turn() {
    let start = Instant::now();
    let failed = |over: Target| {
        let mut tracker = Tracker::stream(start);
        tracker.verdict(Target::Working, start).unwrap();
        tracker.verdict(over, start + ms(1));
        let change = tracker.verdict(Target::TurnFailed, start + ms(10)).unwrap();
        assert_eq!(change.state, State::TurnFailed);
        (tracker, change.turn_ended)
    };
    let (mut tracker, ended) = failed(Target::Working);
    assert!(ended);
    assert!(tracker.state().settled() && !tracker.state().ended());
    assert_eq!(tracker.verdict(SIGN, start + ms(15)), None, "failed still");
    assert_eq!(state(tracker.seen(start + ms(20))), Some(State::Idle));
    let (mut tracker, _) = failed(Target::Working);
    assert_eq!(
        state(tracker.verdict(Target::Working, start + ms(20))),
        Some(State::Working)
    );
    // Under a dialog too, whose answer would leave the session idle. The turn ended with the
    // dialog already.
    let (mut tracker, ended) = failed(PERMISSION);
    assert!(!ended);
    assert_eq!(
        state(tracker.exited(Exit::Failed, start + ms(20))),
        Some(State::Failed)
    );
    assert_eq!(tracker.verdict(Target::TurnFailed, start + ms(30)), None);
}

/// What a failed turn left to review waits for the look at the failure, unless it was reviewed or
/// merged before.
#[test]
fn a_failed_turns_changes_wait_until_the_failure_was_seen() {
    let start = Instant::now();
    let failed = || {
        let mut tracker = Tracker::stream(start);
        tracker.verdict(Target::Working, start).unwrap();
        tracker.verdict(Target::TurnFailed, start + ms(10)).unwrap();
        assert_eq!(tracker.changes(true, start + ms(20)), None);
        tracker
    };
    let seen = |mut tracker: Tracker| state(tracker.seen(start + ms(50)));
    assert_eq!(seen(failed()), Some(State::ReadyForReview));
    let mut reviewed = failed();
    assert_eq!(reviewed.review_opened(start + ms(30)), None);
    assert_eq!(seen(reviewed), Some(State::Idle));
    let mut merged = failed();
    assert_eq!(merged.work_merged(start + ms(30), start + ms(40)), None);
    assert_eq!(seen(merged), Some(State::Idle));
    let mut none = failed();
    assert_eq!(none.changes(false, start + ms(30)), None);
    assert_eq!(seen(none), Some(State::Idle));
    // The next turn's failure says nothing of the last one's changes.
    let mut next = failed();
    next.verdict(Target::Working, start + ms(30)).unwrap();
    next.verdict(Target::TurnFailed, start + ms(40)).unwrap();
    assert_eq!(seen(next), Some(State::Idle));
}

#[test]
fn a_process_taken_over_with_its_turn_failed_is_failed_since_then() {
    let now = Instant::now() + ms(10_000);
    let mut tracker = Tracker::stream(now);
    let begun = Begun::TurnFailed(now - ms(4_000));
    let change = tracker.begun_as(begun, now).unwrap();
    assert_eq!(
        (change.state, change.since, change.turn_ended),
        (State::TurnFailed, now - ms(4_000), false)
    );
}

const STARTUP: State = State::NeedsInput(Reason::Startup);

#[test]
fn a_fresh_start_that_shows_nothing_known_needs_input_after_its_wait() {
    let start = Instant::now();
    let mut tracker = Tracker::fresh(start);
    assert_eq!(
        tracker.due(),
        Some(start + STARTUP_WAIT),
        "woken when the wait ends"
    );
    assert_eq!(tracker.unknown(start + ms(500)), None, "in grace");
    assert_eq!(state(tracker.unknown(start + GRACE)), Some(State::Idle));
    assert_eq!(tracker.unknown(start + STARTUP_WAIT - ms(1)), None);
    let change = tracker.unknown(start + STARTUP_WAIT).unwrap();
    assert_eq!(change.state, STARTUP);
    assert!(!change.turn_ended, "a start is no turn");
    assert_eq!(tracker.due(), None, "nothing waits once it fired");
    assert_eq!(
        tracker.unknown(start + STARTUP_WAIT + ms(500)),
        None,
        "told once"
    );
    // The person answers the screen: the prompt or a turn moves it on.
    assert_eq!(
        state(tracker.verdict(Target::Working, start + STARTUP_WAIT + ms(900))),
        Some(State::Working)
    );
    assert_eq!(
        tracker.unknown(start + STARTUP_WAIT * 2),
        None,
        "a turn disarmed it"
    );
}

#[test]
fn a_screen_a_rule_knows_disarms_the_wait_for_good() {
    let start = Instant::now();
    for target in [IDLE, SIGN, Target::Working, PERMISSION] {
        let mut tracker = Tracker::fresh(start);
        tracker.verdict(target, start + GRACE);
        assert!(
            tracker.due().is_none_or(|due| due < start + STARTUP_WAIT),
            "{target:?}"
        );
        assert_ne!(
            state(tracker.unknown(start + STARTUP_WAIT)),
            Some(STARTUP),
            "{target:?}"
        );
        assert_ne!(tracker.state(), STARTUP, "{target:?}");
    }
}

#[test]
fn a_hold_neither_fires_nor_disarms_the_wait() {
    let start = Instant::now();
    let mut tracker = Tracker::fresh(start);
    assert_eq!(tracker.verdict(Target::Hold, start + STARTUP_WAIT), None);
    assert_eq!(tracker.state(), State::Idle);
    assert_eq!(state(tracker.unknown(start + STARTUP_WAIT)), Some(STARTUP));
}

#[test]
fn a_carried_or_native_session_and_an_exit_never_wait_for_a_start() {
    let start = Instant::now();
    let later = start + STARTUP_WAIT * 2;
    let mut carried = Tracker::new(start);
    assert_eq!(carried.due(), None);
    assert_eq!(state(carried.unknown(later)), Some(State::Idle));
    let mut native = Tracker::stream(start);
    assert_ne!(state(native.unknown(later)), Some(STARTUP));
    let mut ended = Tracker::fresh(start);
    ended.exited(Exit::Stopped, start + ms(10));
    assert_eq!(ended.due(), None);
    assert_eq!(ended.unknown(later), None);
}

#[test]
fn startup_is_the_trackers_own_reason_never_a_rules() {
    assert_eq!(STARTUP.to_string(), "needs input (startup)");
    assert_eq!(Reason::parse("startup"), None);
    assert_eq!(Reason::parse("dialog"), Some(Reason::Dialog));
}
