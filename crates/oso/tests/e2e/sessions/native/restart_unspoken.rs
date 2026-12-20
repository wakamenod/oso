//! A space's new orchestrator that was given no message, over `oso-restart` and at a quit: there
//! is no conversation of it to resume, so nothing of it is left in the record the new instance
//! reads, and the one before it is the space's orchestrator again (ADR 0165, "A session given no
//! message"; ADR 0176, Q-O8). One whose composer holds a draft stays, with the draft. A restart
//! that stays (a dev build's `OSO_DEV_RESTART_FAIL`) keeps both as they were.
//!
//! Must not depend on: the app's internals; what the record leaves out has its own tests.

use std::ffi::OsStr;
use std::fs;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::super::super::harness::{App, emergency_dir};
use super::super::super::worktrees::keys;
use super::hosted::gone_within;
use super::space::{ORCHESTRATOR, enter_space, seeded, wait_for_space};
use super::{Flow, in_composer, text};

/// `flow`'s app, its space in front, whose new orchestrator runs and was given no message: it
/// is the space's in the record. Its restart stops short at `fail`, if any.
fn unspoken(flow: &Flow, fail: Option<&str>) -> App {
    let home = flow.scratch.path().join("home");
    fs::create_dir_all(&home).unwrap();
    let mut set = vec![("HOME", home.as_os_str()), flow.runtime.variable()];
    set.extend(flow.restart_env());
    if let Some(fail) = fail {
        set.push(("OSO_DEV_RESTART_FAIL", OsStr::new(fail)));
    }
    let mut app = App::start_with_config_and_env(&flow.project, &flow.config, &set);
    app.wait_until_ready();
    enter_space(&mut app);
    app.run_command("space-orchestrator-start", None).unwrap();
    flow.wait_for_file("run.1");
    app.wait_for("the composer", in_composer);
    wait_for_space(flow, "the new orchestrator", is_new);
    assert_eq!(lines(flow), 3, "the two there were, and the new one");
    app
}

/// Whether the orchestrator of `space`, as the record has it, is the new one.
fn is_new(space: &Value) -> bool {
    (space["orchestrator"].as_str()).is_some_and(|id| id != ORCHESTRATOR)
        && space["earlier"] == json!([ORCHESTRATOR])
}

/// Whether it is the one before again.
fn is_the_one_before(space: &Value) -> bool {
    space["orchestrator"] == ORCHESTRATOR && space["earlier"] == json!([])
}

/// How many sessions the record has.
fn lines(flow: &Flow) -> usize {
    let state = emergency_dir(&flow.project);
    let record = state.parent().unwrap().join("sessions");
    fs::read_to_string(record).unwrap().lines().count()
}

/// The names of the sessions oso hosts.
fn hosted(state: &Value) -> Vec<&str> {
    (state["sessions"]["sessions"]
        .as_array()
        .into_iter()
        .flatten())
    .filter(|session| session["key"].get("hosted").is_some())
    .filter_map(|session| session["name"].as_str())
    .collect()
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_restart_leaves_nothing_of_an_orchestrator_given_no_message() {
    let (flow, _root, _) = seeded("native-unspoken-restart");
    let mut old = unspoken(&flow, None);
    assert_eq!(hosted(&old.state()).len(), 3, "{:?}", hosted(&old.state()));

    let before = flow.runtime.instances();
    old.run_command("oso-restart", None)
        .expect("oso-restart runs");
    let mut new = App::started_by_a_restart_in(flow.runtime.path(), &before);
    assert!(old.wait_for_exit().success(), "the instance going exits");
    new.wait_until_ready();
    let state = new.wait_for("the sessions there were", |state| {
        hosted(state).contains(&"helper")
    });
    let mut names = hosted(&state);
    names.sort_unstable();
    assert_eq!(names, ["fix-login", "helper"], "no row of the new one");
    exits(&mut new);
    wait_for_space(&flow, "the orchestrator before", is_the_one_before);
    assert_eq!(lines(&flow), 2);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_restart_keeps_an_orchestrator_with_a_draft_and_the_draft() {
    let (flow, _root, _) = seeded("native-unspoken-draft");
    let mut old = unspoken(&flow, None);
    old.send_keys(&keys("not sent yet"));
    old.wait_for("the draft", |state| text(state).contains("not sent yet"));

    let before = flow.runtime.instances();
    old.run_command("oso-restart", None)
        .expect("oso-restart runs");
    let mut new = App::started_by_a_restart_in(flow.runtime.path(), &before);
    assert!(old.wait_for_exit().success(), "the instance going exits");
    new.wait_until_ready();
    new.wait_for("the sessions there were", |state| hosted(state).len() == 3);
    new.wait_for("its composer, the draft in it", |state| {
        in_composer(state) && text(state).contains("not sent yet")
    });
    wait_for_space(&flow, "the new orchestrator still", is_new);
    exits(&mut new);
}

/// Ends `new`, which a restart started: no child of the flow's.
fn exits(new: &mut App) {
    let pid = new.pid();
    let _ = new.exchange("exit", None);
    assert!(gone_within(pid, Duration::from_secs(20)), "{pid} runs on");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_restart_that_stays_keeps_an_orchestrator_given_no_message() {
    let (flow, _root, _) = seeded("native-unspoken-stays");
    let mut old = unspoken(&flow, Some("exit"));
    let before = flow.runtime.instances();
    old.run_command("oso-restart", None)
        .expect("oso-restart runs");
    let mut new = App::started_by_a_restart_in(flow.runtime.path(), &before);
    let since = Instant::now();
    while !new.exited() {
        assert!(since.elapsed() < Duration::from_secs(20), "it stays");
        std::thread::sleep(Duration::from_millis(100));
    }

    // The record has it again, and it takes its first message.
    wait_for_space(&flow, "the new orchestrator still", is_new);
    assert_eq!(lines(&flow), 3);
    old.wait_for("the composer still", in_composer);
    old.send_keys(&keys("hello there"));
    old.send_keys("C-c C-c");
    old.send_keys("C-c C-o");
    old.wait_for("the reply", |state| text(state).contains("reply 1.1"));
    let _ = old.exchange("exit", None);
    old.wait_for_exit();
    wait_for_space(&flow, "the new orchestrator, spoken to", is_new);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_quit_gives_the_place_of_an_orchestrator_given_no_message_back() {
    let (flow, _root, _) = seeded("native-unspoken-quit");
    let mut app = unspoken(&flow, None);
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
    assert_eq!(lines(&flow), 2);
    wait_for_space(&flow, "the orchestrator before", is_the_one_before);
}
