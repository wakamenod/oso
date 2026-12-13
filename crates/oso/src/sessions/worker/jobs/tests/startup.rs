//! A fresh start's wait on the worker ("A start that shows no prompt, as amended", ADR 0121):
//! an unknown screen that never changes, a terminal that drew nothing, a carried session, and a
//! known screen that disarms it.
//!
//! Must not depend on: `app` or `dispatch`; these tests drive the sessions' own
//! parts, with no window and no terminal.

use std::time::Instant;

use super::{core, ms, screen, states};
use crate::sessions::state::{GRACE, Reason, STARTUP_WAIT, State};
use crate::sessions::worker::{EVALUATE_EVERY, Job};

/// A fresh start whose screen no rule knows, and never changes, needs input (startup) once its
/// wait ends, woken by its own timer; a carried session's does not.
#[test]
fn an_unchanging_unknown_start_needs_input_when_its_wait_ends() {
    let start = Instant::now();
    let mut core = core();
    core.handle(Job::Start(1, true), start);
    core.handle(screen("Pick a colour"), start + ms(10));
    assert!(states(&core.tick(start + ms(10))).is_empty(), "in grace");
    assert_eq!(states(&core.tick(start + GRACE)), [State::Idle]);
    assert_eq!(core.due(), Some(start + STARTUP_WAIT));
    assert_eq!(
        states(&core.tick(start + STARTUP_WAIT)),
        [State::NeedsInput(Reason::Startup)]
    );
    assert_eq!(core.due(), None, "nothing waits once it fired");

    // No look at all, as a terminal that drew nothing: the timer alone tells it.
    let mut blank = super::core();
    blank.handle(Job::Start(1, true), start);
    assert_eq!(blank.due(), Some(start + STARTUP_WAIT));
    assert_eq!(
        states(&blank.tick(start + STARTUP_WAIT)),
        [State::NeedsInput(Reason::Startup)]
    );

    let mut carried = super::core();
    carried.handle(Job::Start(1, false), start);
    carried.handle(screen("Pick a colour"), start + ms(10));
    let mut found = carried.tick(start + ms(10));
    found.extend(carried.tick(start + GRACE));
    assert_eq!(states(&found), [State::Idle]);
    assert_eq!(carried.due(), None);
}

/// A known screen in the wait disarms it: the prompt, then an unknown screen, is idle.
#[test]
fn a_known_screen_disarms_a_starts_wait() {
    let start = Instant::now();
    let mut core = core();
    core.handle(Job::Start(1, true), start);
    core.handle(screen("esc to interrupt"), start + GRACE);
    assert_eq!(states(&core.tick(start + GRACE)), [State::Working]);
    core.handle(screen("Pick a colour"), start + STARTUP_WAIT);
    let mut found = core.tick(start + STARTUP_WAIT);
    for n in 1..=8 {
        found.extend(core.tick(start + STARTUP_WAIT + EVALUATE_EVERY * n));
    }
    assert_eq!(states(&found), [State::Done]);
}
