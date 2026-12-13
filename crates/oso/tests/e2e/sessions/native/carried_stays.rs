//! A restart that would carry a native session's turn under way stays, its exit refused once
//! the new instance holds the pipes (a dev build's `OSO_DEV_RESTART_FAIL=exit`; ADR 0281,
//! step 6): the paused stream goes on where it stopped, in the instance going. The rest of
//! the reply is drawn there from the same process, and nothing is drawn twice or started again.
//!
//! Must not depend on: the app's internals; this drives real instances over their sockets.

use std::ffi::OsStr;
use std::time::{Duration, Instant};

use super::super::super::harness::{App, sockets};
use super::carried_streaming::{same_process, transcript_shows, under_way};
use super::{text, tracked};

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_restart_that_stays_has_the_turn_go_on_in_the_instance_going() {
    let fail = [("OSO_DEV_RESTART_FAIL", OsStr::new("exit"))];
    let (flow, mut old, pid, _) = under_way("native-carried-stays", &fail);
    let before = sockets();
    old.run_command("oso-restart", None)
        .expect("oso-restart runs");
    let mut new = App::started_by_a_restart(&before);

    // The new instance closes, as nothing changed in it.
    let since = Instant::now();
    while !new.exited() {
        assert!(since.elapsed() < Duration::from_secs(20), "it stays");
        std::thread::sleep(Duration::from_millis(100));
    }

    // Drawn once, before the turn ends and folds to one line (ADR 0200).
    let shown = text(&old.state());
    assert_eq!(shown.matches("first half").count(), 1, "{shown}");

    // The turn goes on here, from the same process.
    flow.scratch.write("go", b"");
    transcript_shows(&mut old, "second half");
    old.wait_for("the turn ended", |state| tracked(state) != "working");
    let shown = text(&old.state());
    assert!(!shown.contains("Carried over oso-restart."), "{shown}");
    same_process(&flow, pid);
    let _ = old.exchange("exit", None);
    old.wait_for_exit();
}
