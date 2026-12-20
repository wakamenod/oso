//! A send while a session is being attached (ADR 0312, "A send while a session is being
//! attached, as amended"): `oso-restart` with an idle native session through its host, and the
//! person sends in the new instance before it has attached the host, which the dev hook
//! `OSO_DEV_HOST_ATTACH_DELAY_MS` holds back. The message is queued, not held for the person,
//! and goes to the same `claude` once the attach is done, with no second send.
//!
//! Must not depend on: the app's internals; this drives real instances over their sockets.

use std::fs;
use std::time::Duration;

use super::super::super::harness::App;
use super::hosted::{Hosted, gone_within, show_session, shows, turn_ends};
use super::in_composer;
use super::modes::send;

/// What the person sends in the gap: words no row of oso's says.
const MESSAGE: &str = "Paint the green gate";

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_send_while_its_host_is_attached_goes_once_the_attach_is_done() {
    let hosted = Hosted::new("hosted-send-attaching");
    // A restart's new instance inherits the hook: it looks for the hosts 4 s late.
    let mut old = hosted.start(&[("OSO_DEV_HOST_ATTACH_DELAY_MS", "4000".as_ref())]);
    let pid = hosted.start_turn(&mut old);
    hosted.go();
    shows(&mut old, "Second half.");
    turn_ends(&mut old);

    let before = hosted.flow.runtime.instances();
    old.run_command("oso-restart", None)
        .expect("oso-restart runs");
    let mut new = App::started_by_a_restart_in(hosted.flow.runtime.path(), &before);
    assert!(old.wait_for_exit().success(), "the instance going exits");
    new.wait_until_ready();

    show_session(&mut new);
    new.send_keys("i");
    new.wait_for("the composer", in_composer);
    send(&mut new, MESSAGE);
    // Sent before the attach, or the flow shows nothing: the host is no instance's yet.
    let host = hosted.host();
    assert_ne!(
        host.owner,
        Some(new.pid()),
        "attached before the send: {host:?}"
    );

    hosted.owned_by(&new);
    let shown = shows(&mut new, "Answered turn 2.");
    assert_eq!(shown.matches(MESSAGE).count(), 1, "{shown}");
    let read = fs::read_to_string(hosted.flow.scratch.path().join("in.1")).unwrap();
    let times = read.lines().filter(|line| line.contains(MESSAGE)).count();
    assert_eq!(times, 1, "the fake read it {times} times:\n{read}");
    assert!(!gone_within(pid, Duration::ZERO), "its claude {pid} ended");
    assert!(!hosted.started_again(), "a second process");
    let _ = new.exchange("exit", None);
}
