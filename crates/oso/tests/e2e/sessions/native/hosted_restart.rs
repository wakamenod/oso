//! `oso-restart` with a native session's turn under way through its host (ADR 0312, section 6,
//! step 7a): the instance going detaches the host, the new one attaches it as after a crash, and
//! the turn streams on from the same `claude`. The first half is drawn once, and the session
//! says it was carried over.
//!
//! Must not depend on: the app's internals; this drives real instances over their sockets.

use std::time::Duration;

use super::super::super::harness::App;
use super::hosted::{self, Hosted, gone_within, show_session, shows};

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_turn_under_way_goes_on_through_its_host_in_the_new_instance() {
    let hosted = Hosted::with("hosted-restart", &hosted::held_to_its_end());
    let mut old = hosted.start(&[]);
    let pid = hosted.start_turn(&mut old);

    // The new instance inherits the flow's runtime directory, and listens there.
    let before = hosted.flow.runtime.instances();
    old.run_command("oso-restart", None)
        .expect("oso-restart runs");
    let mut new = App::started_by_a_restart_in(hosted.flow.runtime.path(), &before);
    assert!(old.wait_for_exit().success(), "the instance going exits");
    new.wait_until_ready();

    show_session(&mut new);
    shows(&mut new, "Carried over oso-restart.");
    hosted.go();
    let shown = shows(&mut new, "Second half.");
    // Counted while the turn is under way: its end may fold what it drew (ADR 0200). Its
    // result's row says the time it took, folded or not.
    assert_eq!(shown.matches("First half.").count(), 1, "{shown}");
    hosted.end();
    shows(&mut new, "900 ms");
    assert!(!gone_within(pid, Duration::ZERO), "its claude {pid} ended");
    assert!(!hosted.started_again(), "a second process");
    let host = hosted.host();
    assert_eq!(host.owner, Some(new.pid()), "{host:?}");
    let _ = new.exchange("exit", None);
}
