//! The busy mark and the stall line (ADR 0279).
//!
//! Must not depend on: `app` or winit.

use std::time::Duration;

use crate::emergency::Emergency;
use crate::emergency::busy::{Phase, STALL, stall_line};

#[test]
fn a_short_event_says_nothing() {
    assert_eq!(stall_line(Duration::ZERO, Phase::Key, None), None);
    let just_under = STALL - Duration::from_millis(1);
    assert_eq!(
        stall_line(just_under, Phase::Key, Some("forward-char")),
        None
    );
}

#[test]
fn a_stall_names_the_event_and_the_command() {
    assert_eq!(
        stall_line(
            Duration::from_millis(1840),
            Phase::Key,
            Some("query-replace")
        )
        .as_deref(),
        Some("the UI thread was busy for 1840 ms in a key event, which ran query-replace")
    );
    assert_eq!(
        stall_line(STALL, Phase::Frame, None).as_deref(),
        Some("the UI thread was busy for 250 ms in a frame")
    );
}

#[test]
fn the_mark_lasts_as_long_as_the_outer_event() {
    let emergency = Emergency::new(None);
    let busy = &emergency.shared.busy;
    assert_eq!(busy.since(), 0, "waiting for events");
    let outer = emergency.busy(Phase::Window);
    let since = busy.since();
    assert_ne!(since, 0);
    let inner = emergency.busy(Phase::Key);
    assert_eq!(
        busy.since(),
        since,
        "a handler inside another keeps the outer mark"
    );
    drop(inner);
    assert_eq!(busy.since(), since, "only the outer one clears it");
    drop(outer);
    assert_eq!(busy.since(), 0);
}

#[test]
fn a_command_is_named_until_the_next_event() {
    let emergency = Emergency::new(None);
    let busy = &emergency.shared.busy;
    let publisher = emergency.publisher();
    let event = emergency.busy(Phase::Key);
    assert_eq!(busy.command(), None);
    drop(publisher.enter_command("query-replace"));
    assert_eq!(
        busy.command(),
        Some("query-replace"),
        "also after the command ended"
    );
    drop(event);
    let _next = emergency.busy(Phase::Frame);
    assert_eq!(busy.command(), None, "a new event starts with none");
}
