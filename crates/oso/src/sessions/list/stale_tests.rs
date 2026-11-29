//! A session whose state may be old in `*Spaces*` (ADR 0121, Q6 as amended): its terminal is
//! scrolled back and its screen could not be read, which the line under it says, before any
//! reason of its own.
//!
//! Must not depend on: `app`, `dispatch` or `config`; plain data.

use std::time::Instant;

use super::List;
use super::tests::entry;
use crate::sessions::state::{Reason, State};

#[test]
fn a_stale_session_says_why_under_its_row() {
    let now = Instant::now();
    let mut working = entry(1, "r2b", State::Working, now);
    working.stale_screen = true;
    let shown = List::by_state().render(&[working], 100, now);
    let text: Vec<&str> = shown.text.lines().collect();
    assert_eq!(
        text.last().map(|line| line.trim()),
        Some("state may be old: its terminal is scrolled back and its screen could not be read"),
        "{text:?}"
    );

    let mut asking = entry(1, "r2b", State::NeedsInput(Reason::Permission), now);
    asking.stale_screen = true;
    asking.recap = "Do you want to proceed?".to_owned();
    let shown = List::by_state().render(&[asking], 200, now);
    assert!(
        shown
            .text
            .contains("its screen could not be read · Do you want to proceed?"),
        "{:?}",
        shown.text
    );

    let fresh = entry(1, "r2b", State::Working, now);
    let shown = List::by_state().render(&[fresh], 100, now);
    assert!(!shown.text.contains("may be old"));
}
