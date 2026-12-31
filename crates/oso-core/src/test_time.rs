//! A time limit for tests that load alone cannot break.
//!
//! Must not depend on: any other module of the crate, as the tests of each may use it.
//!
//! - [`within`] is for a run that must end in time.
//! - [`costs_its_length`] is for a crafted text that must cost its length, not its square.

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

/// How many times less than its limit a text costs that is not held against its half.
const QUIET: u32 = 5;

/// How many times its limit a text may cost on a slow machine, whatever its half costs.
const SLOWEST: u32 = 10;

/// How many times its half a text costs that costs more than its length. A cost that grows with the length
/// gives 2, and one that grows with its square 4.
const GROWS: u32 = 3;

/// Runs `run` on `text(1)`, and fails with `case` and the times if that costs more than its length; else gives
/// its answer. `text(2)` is the same text with half as many of what is repeated in it. Only `run` is timed.
///
/// A try under a fifth of `limit` is fast enough. If none is, the code may be at fault or the machine slow, so
/// each try is followed by one on the half, which load and a slow machine hold up as much: the half is run
/// twice in it, as a shorter run would get past the other programs more often. It fails if the least time is
/// three times the half's or more, or over ten times `limit`.
///
/// What this gives up: a cost that grows with the length, but is too high, passes up to ten times `limit`; and
/// one that grows a little faster than the length passes too. Keep `limit` many times what `run` takes on a
/// quiet machine.
#[track_caller]
pub(crate) fn costs_its_length<I, T>(
    limit: Duration,
    case: impl Debug,
    text: impl Fn(usize) -> I,
    run: impl Fn(&I) -> T,
) -> T {
    let whole = text(1);
    let mut half = None;
    held_against_half(limit, case, |part| {
        let text = match part {
            1 => &whole,
            _ => &*half.get_or_insert_with(|| text(part)),
        };
        let started = Instant::now();
        for _ in 1..part {
            run(text);
        }
        let answer = run(text);
        (started.elapsed() / part as u32, answer)
    })
}

/// [`costs_its_length`], where `time` runs the text divided by what it is given and says how long that took.
#[track_caller]
fn held_against_half<T>(
    limit: Duration,
    case: impl Debug,
    mut time: impl FnMut(usize) -> (Duration, T),
) -> T {
    let (mut whole, mut half) = (Duration::MAX, Duration::MAX);
    let mut tries = 0;
    loop {
        let (took, answer) = time(1);
        if took < limit / QUIET {
            return answer;
        }
        whole = whole.min(took);
        half = half.min(time(2).0);
        tries += 1;
        if tries == TRIES {
            assert!(
                whole < half * GROWS,
                "{case:?} costs more than its length: {whole:?}, and half of it {half:?}, at the least of {TRIES} tries"
            );
            assert!(
                whole < limit * SLOWEST,
                "{case:?} took {whole:?}, and half of it {half:?}, at the least of {TRIES} tries, over {SLOWEST} times {limit:?}"
            );
            return answer;
        }
    }
}

/// [`held_against_half`] with a limit of 100 ms, where the whole and the half take these milliseconds, the last
/// of them again and again. Gives how often each was run.
fn held(whole: &[u64], half: &[u64]) -> (usize, usize) {
    let mut ran = (0, 0);
    held_against_half(Duration::from_millis(100), "crafted", |part| {
        let (times, ran) = match part {
            1 => (whole, &mut ran.0),
            _ => (half, &mut ran.1),
        };
        let took = times[(*ran).min(times.len() - 1)];
        *ran += 1;
        (Duration::from_millis(took), ())
    });
    ran
}

#[test]
fn a_fast_try_is_not_held_against_its_half() {
    assert_eq!(held(&[19], &[0]), (1, 0));
    // Held up twice.
    assert_eq!(held(&[90, 70, 19], &[10]), (3, 2));
}

#[test]
fn a_slow_machine_and_load_are_no_growth() {
    assert_eq!(held(&[900], &[450]), (TRIES, TRIES));
    assert_eq!(held(&[900, 800, 90, 700], &[45, 400]), (TRIES, TRIES));
    assert_eq!(held(&[900, 90], &[300, 200, 45]), (TRIES, TRIES));
}

#[test]
#[should_panic(expected = "\"crafted\" costs more than its length: 80ms, and half of it 20ms,")]
fn a_square_under_the_limit_fails() {
    held(&[95, 80, 90], &[60, 25, 20, 30]);
}

#[test]
#[should_panic(expected = "\"crafted\" costs more than its length: 60ms, and half of it 20ms,")]
fn three_times_the_half_fails() {
    held(&[60], &[20]);
}

#[test]
#[should_panic(expected = "\"crafted\" took 1s, and half of it 500ms,")]
fn ten_times_the_limit_fails_whatever_the_half_costs() {
    held(&[1000], &[500]);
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
