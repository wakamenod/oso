//! A time limit for tests that load alone cannot break.
//!
//! Must not depend on: any other module of the crate, as the tests of each may use it.
//!
//! - [`within`] is for a run that must end in time.
//! - [`costs_its_length`] is for a crafted text that must cost its length, not its square.

use std::fmt::Debug;
use std::time::{Duration, Instant};

/// How many tries a case of [`within`] has.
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

/// How many tries a text has to be held against its half.
const PAIRS: usize = 15;

/// In how many of them it must cost its length. One try alone may have had its half held up.
const LINEAR: usize = 3;

/// Runs `run` on `text(1)`, and fails with `case` and the times if that costs more than its length; else gives
/// its answer. `text(2)` is the same text with half as many of what is repeated in it. Only `run` is timed.
///
/// A try under a fifth of `limit` is fast enough. If none is, the code may be at fault or the machine slow, so
/// each try runs the half right beside the whole, twice, as then both take as long and load holds them up as
/// much. Each try is judged alone: with more threads than cores, one half that nothing held up can be many
/// times faster than any other try. It passes once three tries took less than three times their half, and fails
/// if fewer of 15 did, or if the least time is over ten times `limit`.
///
/// What this gives up: a cost that grows with the length, but is too high, passes up to ten times `limit`; and
/// one that grows a little faster than the length passes too. So may a square now and then, on a busy machine
/// that holds up three of the halves. Keep `limit` many times what `run` takes on a quiet machine.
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
    let (mut least, mut least_half) = (Duration::MAX, Duration::MAX);
    let mut linear = 0;
    for pair in 0..PAIRS {
        // In turns, so that what slows the later of the two does not always slow the same one.
        let before = (pair % 2 == 1).then(|| time(2).0);
        let (whole, answer) = time(1);
        if whole < limit / QUIET {
            return answer;
        }
        let half = before.unwrap_or_else(|| time(2).0);
        least = least.min(whole);
        least_half = least_half.min(half);
        linear += usize::from(whole < half * GROWS);
        if linear == LINEAR {
            assert!(
                least < limit * SLOWEST,
                "{case:?} took {least:?}, and half of it {least_half:?}, at the least of {} tries, over {SLOWEST} times {limit:?}",
                pair + 1
            );
            return answer;
        }
    }
    panic!(
        "{case:?} costs more than its length: {least:?}, and half of it {least_half:?}, at the least of {PAIRS} tries, of which {linear} took less than {GROWS} times their half"
    );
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
    assert_eq!(held(&[900], &[450]), (LINEAR, LINEAR));
    // One half that nothing held up, far under all else.
    assert_eq!(held(&[900, 800, 700, 850], &[45, 400]), (4, 4));
    // Most halves so, and three not.
    let halves = [
        45, 45, 400, 45, 45, 45, 400, 45, 45, 45, 45, 45, 45, 45, 400,
    ];
    assert_eq!(held(&[900], &halves), (PAIRS, PAIRS));
}

#[test]
#[should_panic(expected = "\"crafted\" costs more than its length: 80ms, and half of it 20ms,")]
fn a_square_under_the_limit_fails() {
    // Two halves are held up.
    held(&[95, 80, 90], &[60, 25, 40, 20]);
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
