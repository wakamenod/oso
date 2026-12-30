//! A native session through its host, its turn under way, when oso crashes (ADR 0312, step
//! 7a): the next oso on the same state directory takes it over from the host, with the same
//! `claude`. The first half is drawn once, the rest streams in, and the session says it kept
//! running.
//!
//! Must not depend on: the app's internals; this drives real instances over their sockets.

use std::time::Duration;

use super::hosted::{self, Hosted, gone_within, show_session, shows, turn_ends};

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_turn_under_way_goes_on_in_the_next_oso_with_its_own_process() {
    let hosted = Hosted::with("hosted-crash-mid-turn", &hosted::held_to_its_end());
    let mut first = hosted.start(&[]);
    let pid = hosted.start_turn(&mut first);
    first.crash();

    // Taken over at its start: the echo says so, then that the agent channel is on.
    let mut next = hosted.start(&[]);
    show_session(&mut next);
    shows(&mut next, "Kept running while oso was not (1 min).");
    hosted.go();
    let shown = shows(&mut next, "Second half.");
    // Counted while the turn is under way: its end may fold what it drew (ADR 0200).
    assert_eq!(shown.matches("First half.").count(), 1, "{shown}");
    hosted.end();
    // One brought back has its composer hidden, whose state row says the turn's end (ADR 0308).
    assert_eq!(next.state()["composer"]["hidden"], true);
    next.send_keys("a");
    turn_ends(&mut next);
    assert!(!gone_within(pid, Duration::ZERO), "its claude {pid} ended");
    assert!(!hosted.started_again(), "a second process");
    let host = hosted.host();
    assert_eq!(host.owner, Some(next.pid()), "{host:?}");
    let _ = next.exchange("exit", None);
}
