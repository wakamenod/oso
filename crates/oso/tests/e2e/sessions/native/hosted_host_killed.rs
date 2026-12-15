//! A native session's host killed while its turn is under way (ADR 0312, section 9, step 7a):
//! the session says its host ended unexpectedly and stays stopped, marked failed, and its
//! `claude`, which nothing reads any more, is ended within 5 s, by its ID and its start.
//!
//! Must not depend on: the app's internals; this drives real instances over their sockets, and
//! kills only the host proven in the flow's own runtime directory.

use std::time::Duration;

use super::hosted::{Hosted, gone_within, shows};

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_killed_host_stops_its_session_and_its_claude_is_ended() {
    let hosted = Hosted::new("hosted-host-killed");
    let mut app = hosted.start(&[]);
    let pid = hosted.start_turn(&mut app);
    let host = hosted.host();
    hosted.flow.runtime.kill_host(&host);

    shows(&mut app, "claude's host ended unexpectedly.");
    // Ended with no status, as a `claude` that dies is: failed, and not running.
    app.wait_for("the session failed", |state| {
        state["modeline"]
            .as_str()
            .is_some_and(|modeline| modeline.contains("failed"))
    });
    // Its fake waits for a word that never comes: oso ends it after 5 s.
    assert!(
        gone_within(pid, Duration::from_secs(10)),
        "its claude {pid} runs"
    );
    std::thread::sleep(Duration::from_secs(1));
    assert!(!hosted.started_again(), "resumed by itself");
    let _ = app.exchange("exit", None);
}
