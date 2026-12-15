//! A host left with no oso past its orphan timeout, made 2 s by a dev hook (ADR 0312, step
//! 7a): it ends its `claude`, then itself, and the next oso shows the session stopped, with
//! nothing to attach.
//!
//! Must not depend on: the app's internals; this drives real instances over their sockets.

use std::time::Duration;

use super::hosted::{Hosted, gone_within};

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_orphaned_host_past_its_timeout_ends_its_claude_and_itself() {
    let hosted = Hosted::new("hosted-orphan-timeout");
    let mut first = hosted.start(&[("OSO_DEV_HOST_ORPHAN_MS", "2000".as_ref())]);
    let pid = hosted.start_turn(&mut first);
    let host = hosted.host();
    first.crash();

    assert!(
        gone_within(pid, Duration::from_secs(15)),
        "its claude {pid} runs"
    );
    assert!(
        gone_within(host.pid, Duration::from_secs(5)),
        "its host {} runs",
        host.pid
    );
    let mut next = hosted.start(&[]);
    std::thread::sleep(Duration::from_secs(2));
    let echo = next.state()["echo"].as_str().unwrap_or_default().to_owned();
    assert!(!echo.contains("Reattached"), "{echo}");
    assert!(!echo.contains("not attached"), "{echo}");
    assert!(hosted.flow.runtime.hosts().is_empty());
    assert!(!hosted.started_again(), "resumed by itself");
    let _ = next.exchange("exit", None);
}
