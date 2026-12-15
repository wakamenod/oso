//! Two osos of one state directory and a host (ADR 0312, section 9, step 7a): one that starts
//! while another has the host leaves it, and counts it; once that one crashes, the person's `a`
//! attaches it, with the same `claude`. Two that start together on an orphaned host: one
//! attaches it, the other counts it.
//!
//! Must not depend on: the app's internals; this drives real instances over their sockets.

use std::time::Duration;

use super::hosted::{Hosted, echo_says, gone_within, host_row, show_session, shows};
use super::in_composer;
use super::modes::send;

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn another_osos_host_is_left_then_attached_by_a_once_orphaned() {
    let hosted = Hosted::new("hosted-two-osos");
    let mut first = hosted.start(&[]);
    let pid = hosted.start_turn(&mut first);
    let host = hosted.host();

    // Another oso of the state directory leaves the host to the first.
    let mut second = hosted.start(&[]);
    echo_says(
        &mut second,
        "1 session host not attached: M-x session-hosts",
    );
    first.crash();

    // Orphaned, it is attached by the person's `a`.
    let row = host_row(&mut second, host.pid);
    assert!(row.contains("orphaned"), "{row}");
    second.send_keys("a");
    show_session(&mut second);
    shows(&mut second, "Kept running while oso was not (1 min).");
    hosted.go();
    shows(&mut second, "Second half.");
    second.send_keys("i");
    second.wait_for("the composer", in_composer);
    send(&mut second, "two");
    shows(&mut second, "Answered turn 2.");
    assert!(!gone_within(pid, Duration::ZERO), "its claude {pid} ended");
    assert!(!hosted.started_again(), "a second process");
    second.crash();

    // Two that start together: one owner, and the other counts the host.
    let mut third = hosted.start(&[]);
    let mut fourth = hosted.start(&[]);
    let hosts = hosted.flow.runtime.wait_for_hosts(
        "an owner",
        |hosts| matches!(hosts, [host] if host.owner.is_some()),
    );
    let owner = hosts[0].owner;
    let other = if owner == Some(third.pid()) {
        &mut fourth
    } else {
        assert_eq!(owner, Some(fourth.pid()), "owned by neither");
        &mut third
    };
    echo_says(other, "1 session host not attached: M-x session-hosts");
    let _ = third.exchange("exit", None);
    let _ = fourth.exchange("exit", None);
}
