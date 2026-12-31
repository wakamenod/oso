//! What `oso-restart` hands over of runs, in the running app (ADR 0361, step 8c).
//!
//! Must not depend on: a tool installed; the stand-in for `cargo` is what runs.

use std::time::{Duration, Instant};

use super::{Flow, asks};
use crate::harness::App;
use crate::typing;

/// `flow` in the instance that `oso-restart` starts, on the project's file `name`, and the instance that went. The new
/// one is to be dropped first: the log of the old one ends only with it.
pub(super) fn restarted(mut flow: Flow, name: &str) -> (App, Flow) {
    let before = flow.app.instances_beside();
    flow.app
        .send_keys(&format!("M-x {} RET", typing("oso-restart")));
    let new = App::started_by_a_restart_of(&flow.app, &before);
    let mut old = std::mem::replace(&mut flow.app, new);
    assert!(old.wait_for_exit().success(), "the instance going exits");
    flow.app.wait_until_ready();
    flow.app.wait_for("the file's project", |state| {
        let project = (state["modeline"].as_str()).is_some_and(|line| line.contains("shop"));
        project && state["buffer"]["name"] == *name && state["buffer"]["secret"] == false
    });
    (old, flow)
}

/// The tests' command shows once: not again after a restart, where the last command also runs again. That
/// one runs no tests here, as each run of tests counts as one that the person saw.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn after_a_restart_the_tests_run_at_once_and_so_does_the_last_command() {
    let mut flow = Flow::new("run-tests-restart", true);
    let file = "test --lib";
    flow.shows("C-c c f", &format!("cargo {file}"));
    flow.app.send_keys("RET");
    flow.ran(&[file]);
    flow.app
        .wait_for("the end", |state| state["modeline"].is_null());

    // The tests at each save, which no restart hands over.
    let on_save = |state: &serde_json::Value| {
        (state["modeline"].as_str()).is_some_and(|line| line.contains("tests on save"))
    };
    flow.app.send_keys("C-c c s");
    flow.app.wait_for("the tests at each save", on_save);

    // A row of the project's file is the last command.
    flow.app.send_keys("C-c c c");
    let build = |state: &serde_json::Value| {
        let rows = state["prompts"][0]["completion"]["rows"].as_array();
        rows.and_then(|rows| rows.iter().position(|row| row == "cargo build"))
    };
    let state = flow
        .app
        .wait_for("the project's build", |state| build(state).is_some());
    let down = "C-n ".repeat(build(&state).unwrap());
    flow.app.send_keys(&format!("{down}RET"));
    flow.ran(&[file, "build"]);
    flow.app
        .wait_for("the end", |state| state["modeline"].is_null());

    let (_old, mut flow) = restarted(flow, "lib.rs");
    // The tests ran in the old oso alone, so the new one does not turn it on either.
    flow.says_to("C-c c s", "No tests ran in this project yet");
    assert!(!on_save(&flow.app.state()));
    // The last command is a program and its words still: as text, a shell would find another cargo.
    flow.app.send_keys("C-c c r");
    flow.ran(&[file, "build", "build"]);
    let state = flow
        .app
        .wait_for("the end", |state| state["modeline"].is_null());
    assert!(!asks(&state), "{state}");
    // The tests of the file are found on a thread, so the key may come too early.
    let started = Instant::now();
    loop {
        flow.app.send_keys("C-c c f");
        let state = flow.app.wait_for("the end, or why none ran", |state| {
            let says = state["echo"].as_str().is_some_and(|echo| !echo.is_empty());
            state["modeline"].is_null() || asks(state) || says
        });
        assert!(!asks(&state), "the command shows again: {state}");
        if state["modeline"].is_null() {
            break;
        }
        let late = started.elapsed() > Duration::from_secs(20);
        let early = state["echo"].to_string().contains("not known yet");
        assert!(early && !late, "{state}");
    }
    flow.ran(&[file, "build", "build", file]);
}
