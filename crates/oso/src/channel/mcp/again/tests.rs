//! When a bridge connects again, by a clock the test moves.
//!
//! Must not depend on: a socket or the time of day.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use super::{Again, PAUSES, SPREAD, Tried, Why, came_to, spread};
use crate::channel::mcp::Failed;
use crate::channel::wire::{RESTARTING, TOO_MANY, TOO_MANY_WAIT};

const NOW: Duration = Duration::ZERO;

/// Tries whose follower exists while the cell says so.
fn again(newer: bool) -> (Again, Rc<Cell<bool>>) {
    let there = Rc::new(Cell::new(newer));
    let asked = Rc::clone(&there);
    (Again::asking(Box::new(move |_| asked.get())), there)
}

/// Moves `now` to the next look, if one is to come, and says whether it connects.
fn look(again: &mut Again, now: &mut Instant, wait: Duration) -> Option<bool> {
    *now += again.due_in(*now)?;
    Some(again.look(*now, Some(1), wait))
}

#[test]
fn an_end_is_followed_for_a_minute_and_only_to_a_new_instance() {
    let (mut away, _) = again(false);
    let start = Instant::now();
    let mut now = start;
    away.lost(Why::Ended, now);
    let mut looks = 0;
    while let Some(connects) = look(&mut away, &mut now, NOW) {
        assert!(!connects, "nobody took over");
        looks += 1;
    }
    assert_eq!(looks, PAUSES.len());
    assert_eq!(now - start, Duration::from_secs(60), "then it stops");

    let (mut follows, there) = again(false);
    follows.lost(Why::Ended, now);
    assert_eq!(look(&mut follows, &mut now, NOW), Some(false));
    there.set(true);
    assert_eq!(look(&mut follows, &mut now, NOW), Some(true));
    follows.tried(Tried::Over, now);
    assert_eq!(follows.due_in(now), None);
}

#[test]
fn the_first_connection_waits_a_random_time_once() {
    let (mut again, _) = again(true);
    let mut now = Instant::now();
    again.lost(Why::Ended, now);
    let wait = Duration::from_millis(3700);
    assert_eq!(look(&mut again, &mut now, wait), Some(false));
    assert_eq!(again.due_in(now), Some(wait));
    assert_eq!(look(&mut again, &mut now, wait), Some(true));
    again.tried(Tried::Away, now);
    assert_eq!(look(&mut again, &mut now, wait), Some(true), "no second");
    for _ in 0..100 {
        assert!(spread() < SPREAD);
    }
    assert!((0..100).any(|_| spread() != spread()), "it is random");
}

#[test]
fn a_cancelled_call_tries_the_same_instance_and_then_only_a_new_one() {
    let (mut again, there) = again(false);
    let mut now = Instant::now();
    again.lost(Why::Cancelled, now);
    assert_eq!(look(&mut again, &mut now, NOW), Some(true));
    // oso has not seen the old connection end yet: once more, then no more.
    again.tried(Tried::Refused, now);
    assert_eq!(look(&mut again, &mut now, NOW), Some(true));
    again.tried(Tried::Refused, now);
    assert_eq!(again.due_in(now), None);
    // The person stopped the channel meanwhile: it is left stopped.
    again.lost(Why::Cancelled, now);
    assert_eq!(look(&mut again, &mut now, NOW), Some(true));
    again.tried(Tried::Away, now);
    assert_eq!(look(&mut again, &mut now, NOW), Some(false));
    there.set(true);
    assert_eq!(look(&mut again, &mut now, NOW), Some(true));
}

#[test]
fn a_refusal_ends_it_and_a_crowd_is_waited_out() {
    let (mut again, _) = again(true);
    let mut now = Instant::now();
    again.lost(Why::Ended, now);
    assert_eq!(look(&mut again, &mut now, NOW), Some(true));
    again.tried(Tried::Crowded, now);
    assert_eq!(look(&mut again, &mut now, NOW), Some(true));
    again.tried(Tried::Refused, now);
    assert_eq!(again.due_in(now), None);
    let refused = |why: &str| came_to(&Failed::Refused(why.into()));
    assert_eq!(refused(TOO_MANY), Tried::Crowded);
    assert_eq!(refused(TOO_MANY_WAIT), Tried::Crowded);
    assert_eq!(refused(RESTARTING), Tried::Away);
    assert_eq!(refused("not let in unasked"), Tried::Refused);
    assert_eq!(came_to(&Failed::Unreached("gone".into())), Tried::Away);
    assert_eq!(came_to(&Failed::Broken("protocol".into())), Tried::Over);
}

#[test]
fn a_bridge_of_no_session_never_tries() {
    let mut again = Again::default();
    let now = Instant::now();
    again.lost(Why::Ended, now);
    again.lost(Why::Cancelled, now);
    assert_eq!(again.due_in(now), None);
}
