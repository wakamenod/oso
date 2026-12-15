//! A host this oso shares no version with, played by a dev hook that makes oso say a newer
//! protocol (ADR 0312, section 9, step 7a): not attached, counted in the echo, listed as from a
//! newer oso, and stopped by `k` and `y`.
//!
//! Must not depend on: the app's internals; this drives real instances over their sockets.

use std::time::Duration;

use super::hosted::{Hosted, echo_says, gone_within, host_row};

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_host_of_another_protocol_is_listed_and_stopped_by_k() {
    let hosted = Hosted::new("hosted-skew");
    let mut first = hosted.start(&[]);
    let pid = hosted.start_turn(&mut first);
    let host = hosted.host();
    first.crash();

    let mut next = hosted.start(&[("OSO_DEV_HOST_VERSIONS", "3-3".as_ref())]);
    echo_says(&mut next, "1 session host not attached: M-x session-hosts");
    let row = host_row(&mut next, host.pid);
    assert!(row.contains("from a newer oso"), "{row}");
    next.send_keys("k");
    next.wait_for("the stop's question", |state| {
        state["prompts"][0]["prompt"]
            .as_str()
            .is_some_and(|prompt| prompt.starts_with(&format!("Stop session host {}", host.pid)))
    });
    next.send_keys("y");
    assert!(
        gone_within(host.pid, Duration::from_secs(10)),
        "its host runs"
    );
    assert!(
        gone_within(pid, Duration::from_secs(5)),
        "its claude {pid} runs"
    );
    assert!(!hosted.started_again(), "resumed by itself");
    let _ = next.exchange("exit", None);
}
