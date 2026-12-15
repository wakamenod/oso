//! `oso-restart` waits for a native session's turn (ADR 0165, part 4b), with the composer's
//! fake `claude -p`, whose turn ends only once the flow writes its release file: the restart
//! starts no instance while the turn runs, and once the session has been idle for the hold,
//! the new instance takes over; `C-g` cancels a restart that waits. A message queued while a
//! restart or an exit waits goes once the turn ends, and the restart or the exit follows its
//! turn (ADR 0165, parts 2a and 4b, amended 2026-11-29).
//!
//! Must not depend on: the app's internals; what holds the restart, the echo and the cancel
//! have their own tests.
//!
//! Its session has no host (`[sessions] host = false`), and no pipes: a turn holds a restart
//! that ends the session first. One a restart carries, through its host or its pipes, holds it
//! only while what it does cannot be carried part way (ADR 0281, section 3; ADR 0312, section
//! 6).

use std::fs;
use std::time::Duration;

use super::super::super::harness::App;
use super::super::super::spaces::trust_restricted;
use super::super::super::worktrees::keys;
use super::compose::COMPOSE_FAKE;
use super::{Flow, MESSAGE, in_composer, tracked};

/// How long a flow watches that no instance starts: past the 2 s hold.
const WATCHED: Duration = Duration::from_secs(3);

/// A flow whose native session has its first turn under way, the fake holding it until
/// `release.1`, with the transcript selected.
fn turn_under_way(test: &str) -> (Flow, App) {
    let flow = Flow::new(test).without_hosts();
    let fake = flow.scratch.path().join("fake-claude");
    let script = COMPOSE_FAKE.replace("DIR", &flow.scratch.path().display().to_string());
    fs::write(&fake, script).unwrap();
    let init = r#"{"type":"system","subtype":"init","cwd":"/w","session_id":"s","model":"m"}"#;
    flow.scratch
        .write("stream.jsonl", format!("{init}\n").as_bytes());
    let mut app = flow.start();
    app.open_file(&flow.project.join("notes.md"));
    trust_restricted(&mut app, "proj");
    app.wait_for("the project trusted", |state| {
        state["modeline"]
            .as_str()
            .is_some_and(|modeline| !modeline.contains("restricted"))
    });
    app.run_command("claude", None).unwrap();
    app.wait_for("the composer", in_composer);
    app.send_keys(&keys(MESSAGE));
    app.send_keys("C-c C-c");
    app.send_keys("C-c C-o");
    app.wait_for("the transcript", |state| {
        state["buffer"]["name"] == "*claude: proj*"
    });
    assert_eq!(flow.wait_for_file("sent.1").trim(), MESSAGE);
    app.wait_for("the turn under way", |state| tracked(state) == "working");
    (flow, app)
}

/// Runs `oso-restart`, which waits for the session, and returns the instances there were
/// before.
fn restart_waits(app: &mut App) -> Vec<u32> {
    let before = app.instances_beside();
    app.run_command("oso-restart", None)
        .expect("oso-restart runs");
    app.wait_for("the restart to wait", |state| {
        state["echo"].as_str().is_some_and(|echo| {
            echo.contains("oso-restart waits for *claude: proj* to be idle; C-g cancels")
        })
    });
    before
}

/// Asserts that no instance starts beside `app` for [`WATCHED`].
fn no_instance_starts(app: &App, before: &[u32]) {
    std::thread::sleep(WATCHED);
    let new: Vec<u32> = (app.instances_beside().into_iter())
        .filter(|pid| !before.contains(pid))
        .collect();
    assert!(new.is_empty(), "an instance started: {new:?}");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn oso_restart_waits_for_a_native_turn_then_restarts() {
    let (flow, mut old) = turn_under_way("native-restart-wait");
    let before = restart_waits(&mut old);
    no_instance_starts(&old, &before);
    // The turn ends: once the session has been idle for the hold, the restart begins.
    flow.scratch.write("release.1", b"");
    let mut new = App::started_by_a_restart_of(&old, &before);
    assert!(old.wait_for_exit().success(), "the instance going exits");
    new.wait_until_ready();
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_message_queued_while_a_restart_waits_goes_and_the_restart_follows() {
    let (flow, mut old) = turn_under_way("native-restart-wait-queue");
    let before = restart_waits(&mut old);
    // While the turn runs, the person's message waits in the queue.
    old.send_keys("i");
    old.wait_for("the composer", in_composer);
    old.send_keys(&keys("second"));
    old.send_keys("C-c C-c");
    assert!(
        !flow.scratch.path().join("sent.2").exists(),
        "not written while busy"
    );
    // The turn ends: the queued message goes, though the restart waits, as it would refuse a
    // queued message once it began.
    flow.scratch.write("release.1", b"");
    assert_eq!(flow.wait_for_file("sent.2").trim(), "second");
    let echo = old.state()["echo"].as_str().unwrap_or_default().to_owned();
    assert!(!echo.contains("queued message"), "{echo}");
    // That turn holds the restart in turn; once it ends, the restart begins.
    no_instance_starts(&old, &before);
    flow.scratch.write("release.2", b"");
    let mut new = App::started_by_a_restart_of(&old, &before);
    assert!(old.wait_for_exit().success(), "the instance going exits");
    new.wait_until_ready();
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_message_queued_while_an_exit_waits_goes_before_the_exit() {
    let (flow, mut app) = turn_under_way("native-quit-wait-queue");
    app.send_keys("i");
    app.wait_for("the composer", in_composer);
    app.send_keys(&keys("second"));
    app.send_keys("C-c C-c");
    assert!(
        !flow.scratch.path().join("sent.2").exists(),
        "not written while busy"
    );
    // `C-x C-c` asks, a turn being under way: `w` waits for it.
    app.send_keys("C-x C-c");
    app.wait_for("the exit's question", |state| {
        state["prompts"][0]["prompt"]
            .as_str()
            .is_some_and(|label| label.ends_with("(y, n or w)"))
    });
    app.send_keys("w");
    app.wait_for("the exit waits", |state| {
        state["echo"]
            .as_str()
            .is_some_and(|echo| echo.starts_with("Quitting when idle"))
    });
    // The turn ends: the queued message goes rather than being lost with the exit.
    flow.scratch.write("release.1", b"");
    assert_eq!(flow.wait_for_file("sent.2").trim(), "second");
    // Its turn holds the exit in turn; once it ends, oso exits.
    std::thread::sleep(WATCHED);
    assert!(!app.exited(), "it exited while the turn ran");
    flow.scratch.write("release.2", b"");
    assert!(app.wait_for_exit().success(), "it exits once idle");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn c_g_cancels_a_restart_that_waits_for_a_native_turn() {
    let (flow, mut app) = turn_under_way("native-restart-wait-cancel");
    let before = restart_waits(&mut app);
    app.send_keys("C-g");
    app.wait_for("the wait cancelled", |state| {
        state["echo"] == "Restart when idle cancelled"
    });
    flow.scratch.write("release.1", b"");
    app.wait_for("the turn's end", |state| {
        let tracked = tracked(state);
        !tracked.is_empty() && tracked != "working"
    });
    no_instance_starts(&app, &before);
    assert!(!app.exited(), "the instance stays");
}
