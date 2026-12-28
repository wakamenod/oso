//! A time limit for tests that load alone cannot break.
//!
//! Must not depend on: any other module of the crate, as the tests of each may use it.

use std::fmt::Debug;
use std::time::{Duration, Instant};

/// How many tries a case has.
const TRIES: usize = 5;

/// Runs `run` again until it takes less than `limit`, and returns that try's answer. Fails with
/// `case` and the least time if no try does. Other programs on the machine hold up a try now and
/// then; code whose cost grows faster than its input is over the limit in every one.
///
/// Keep `limit` many times what `run` takes on a quiet machine, and far under what the slow
/// version it guards against takes.
#[track_caller]
pub(crate) fn within<T>(limit: Duration, case: impl Debug, mut run: impl FnMut() -> T) -> T {
    let mut least = Duration::MAX;
    for _ in 0..TRIES {
        let started = Instant::now();
        let answer = run();
        let took = started.elapsed();
        if took < limit {
            return answer;
        }
        least = least.min(took);
    }
    panic!("{case:?} took {least:?} at the least of {TRIES} tries, over {limit:?}");
}

#[test]
fn a_try_held_up_is_run_again() {
    let mut tries = 0;
    let answer = within(Duration::from_millis(50), "held up", || {
        tries += 1;
        if tries == 1 {
            std::thread::sleep(Duration::from_millis(60));
        }
        tries
    });
    assert!(answer > 1);
}

#[test]
#[should_panic(expected = "\"slow\" took")]
fn slow_in_every_try_fails() {
    within(Duration::from_millis(1), "slow", || {
        std::thread::sleep(Duration::from_millis(2));
    });
}
