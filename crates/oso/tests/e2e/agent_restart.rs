//! A hosted session restarts oso through its `restart` tool (ADR 0230), called by its fake
//! `claude`'s `oso mcp`, as in `session_tools`. With no new build installed it asks even as
//! `[sessions] agents_restart_without_asking` allows it, and says so; `y` answers the call at
//! once, and oso restarts as `oso-restart` does: the new instance carries the session, says at
//! whose request it started, and the bridge connects to it by itself, before its next call.
//! A buffer that may hold secrets, shown, refuses the call in `oso-restart`'s own words; `n`
//! refuses it, and the same call for a minute after, with no question.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test: when it asks, the
//! question's words and the configuration's reading have their own tests.

use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::harness::App;
use super::session_tools::{Bridge, FAKE, answer, run_in};
use super::worktrees::{DEADLINE, Flow, keys, terminal};

/// Lets a session the person started restart oso without asking, into a new build.
const ALLOWED: &str = "agents_restart_without_asking = true\n";

/// Starts an instance in `flow`'s repository and a session at its root, and returns the
/// instance and that session's bridge.
fn hosted(flow: &Flow) -> (App, Bridge) {
    let (mut app, _) = flow.start();
    app.send_keys("C-c a c");
    let run = run_in(flow, &flow.repo);
    app.wait_for("the session's terminal", |state| {
        terminal(state, "*claude: repo*").is_some()
    });
    let bridge = Bridge::start(flow, &run);
    (app, bridge)
}

/// Runs `command` with `M-x` and waits until the echo area says `said`.
fn run(app: &mut App, command: &str, said: &str) {
    app.send_keys(&format!("M-x {} RET", keys(command)));
    app.wait_for(said, |state| {
        state["echo"]
            .as_str()
            .is_some_and(|echo| echo.contains(said))
    });
}

/// The rows of `*Messages*`, shown for a moment.
fn messages(app: &mut App) -> String {
    app.send_keys(&format!("C-x b {} RET", keys("*Messages*")));
    let rows = app.call("get-text", Some(json!({ "start_row": 0, "rows": 200 })));
    app.send_keys("C-x b RET");
    let rows = rows["rows"].as_array().cloned().unwrap_or_default();
    rows.iter()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_session_restarts_oso_on_the_persons_y_and_its_bridge_follows() {
    let flow = Flow::with_fake("agent-restart", ALLOWED, FAKE);
    let (mut old, mut bridge) = hosted(&flow);
    run(
        &mut old,
        "agent-restarts-ask",
        "Agents' restarts of oso ask you first, until agent-restarts-allow",
    );

    let before = old.instances_beside();
    let id = bridge.call_when_free(&mut old, "restart", &json!({}));
    let asked = answer(&mut old, &bridge, "y");
    assert!(
        asked.contains("let session \"repo\" restart oso with no new build installed?"),
        "{asked}"
    );
    let (said, error) = bridge.result(id);
    assert!(!error, "{said}");
    assert_eq!(said["restarting"], true, "{said}");
    assert_eq!(said["asked"], true, "{said}");
    assert_eq!(said["new_binary"], false, "{said}");

    let mut new = App::started_by_a_restart_of(&old, &before);
    assert!(old.wait_for_exit().success(), "the instance going exits");
    new.wait_until_ready();
    new.wait_for("the carried session", |state| {
        terminal(state, "*claude: repo*").is_some_and(|terminal| terminal["running"] == true)
    });
    let said = messages(&mut new);
    assert!(
        said.contains("Agent: restarted at session \"repo\"'s request"),
        "{said}"
    );

    // The bridge connects to the new instance with no call, and nobody is asked (ADR 0121).
    let deadline = Instant::now() + DEADLINE;
    while !bridge.said().contains("connected to oso again") {
        assert!(Instant::now() < deadline, "{}", bridge.said());
        thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(new.state()["prompts"], json!([]));
    // Its next call is answered there.
    let deadline = Instant::now() + DEADLINE;
    loop {
        let (listed, error) = bridge.tool("session_list", json!({}));
        if !error {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the bridge never came back: {listed}"
        );
        thread::sleep(Duration::from_millis(200));
    }
    flow.exit_with(0);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_restart_is_refused_while_a_secret_shows_and_after_the_persons_n() {
    let flow = Flow::with_fake("agent-restart-refused", ALLOWED, FAKE);
    let (mut app, mut bridge) = hosted(&flow);
    app.open_file(&flow.repo.join(".env"));
    app.wait_for(".env shown", |state| state["buffer"]["name"] == ".env");
    // It is judged once it has loaded; until then a restart asks the person.
    app.wait_until_ready();
    let (said, error) = bridge.tool_when_free("restart", &json!({}));
    assert!(error, "{said}");
    assert_eq!(
        said, "cannot hand over while a buffer that may hold secrets is shown",
        "{said}"
    );

    app.send_keys(&format!("C-x b {} RET", keys("*claude: repo*")));
    app.wait_for("the session shown", |state| {
        state["buffer"]["name"] == "*claude: repo*"
    });
    let before = app.instances_beside();
    let id = bridge.call_when_free(&mut app, "restart", &json!({}));
    // No new build: it asks, as the configuration allows.
    let asked = answer(&mut app, &bridge, "n");
    assert!(asked.contains("with no new build installed?"), "{asked}");
    let (said, error) = bridge.result(id);
    assert!(error, "{said}");
    assert!(
        said.as_str().is_some_and(|said| said.contains("decision")),
        "{said}"
    );
    // The same call within the minute: refused at once, and nobody is asked.
    let (said, error) = bridge.tool("restart", json!({}));
    assert!(error, "{said}");
    assert!(
        said.as_str().is_some_and(|said| said.contains("decision")),
        "{said}"
    );
    let state = app.state();
    assert_eq!(state["prompts"], json!([]));
    assert_eq!(app.instances_beside(), before, "another instance started");
    assert!(!app.exited(), "the instance went");
    flow.exit_with(0);
}
