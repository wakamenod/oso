//! `space_close`'s rules: which sessions keep a space open, and what is said (ADR 0219).
//!
//! Must not depend on: the app or threads; the rules are plain data and functions.

use super::super::archive::NotIdle;
use super::{
    Standing, close_dropped_said, close_waits_said, closed_said, keeps_open, registry_keeps_open,
};

/// Only a session settled on screen whose process oso knows lets the space close; every other
/// keeps it open, named, as the person's `space-close` names one.
#[test]
fn only_a_settled_session_with_a_known_process_lets_a_space_close() {
    assert_eq!(keeps_open("w", "fix", Standing::Settled { pid: 7 }), None);
    for (standing, says) in [
        (Standing::Busy, "is working or needs input"),
        (Standing::Drafting, "has text in its input box"),
        (
            Standing::ScrolledBack,
            "is scrolled back, so oso cannot read its input box",
        ),
        (Standing::Starting, "is starting"),
        (Standing::Stopping, "is being stopped"),
        (Standing::NoProcess, "does not know the process"),
    ] {
        let why = keeps_open("w", "fix", standing).unwrap();
        assert!(why.contains(says), "{why}");
        assert!(why.contains("session \"w\""), "{why}");
        assert!(why.ends_with("the space stays open"), "{why}");
    }
}

/// A background shell keeps the space open, as it keeps `session_archive` from stopping a
/// session (ADR 0179).
#[test]
fn a_background_shell_keeps_a_space_open() {
    let why = registry_keeps_open("w", "fix", NotIdle::Shell);
    assert!(why.contains("background shell"), "{why}");
    assert!(why.starts_with("session \"w\" of space \"fix\""), "{why}");
}

/// What is said quotes the agent's and the space's names, so that no character of theirs
/// changes how the line reads.
#[test]
fn what_is_said_names_the_caller_and_the_space_quoted() {
    assert_eq!(
        closed_said("orch", "fix-login", false, 0),
        "session \"orch\" closed space \"fix-login\"; space-reopen opens it again"
    );
    // The web pages only it had close with it (ADR 0253).
    assert_eq!(
        closed_said("orch", "fix-login", false, 3),
        "session \"orch\" closed space \"fix-login\"; 3 web pages only it had are closed; space-reopen opens it again"
    );
    assert!(closed_said("o", "f", true, 1).contains("; 1 web page only it had is closed;"));
    let after = closed_said("orch", "fix-login", true, 0);
    assert!(after.contains("after its turn"), "{after}");
    let waits = close_waits_said("orch\u{202e}", "fix");
    assert!(waits.contains("\\u{202e}"), "{waits}");
    assert!(waits.ends_with("once its turn ends"), "{waits}");
    let dropped = close_dropped_said("orch", "fix", "its session stopped");
    assert!(
        dropped.ends_with("dropped: its session stopped"),
        "{dropped}"
    );
}
