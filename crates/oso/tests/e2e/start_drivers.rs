//! What an agent's start runs on (ADR 0341, step 9.1), called by a hosted session's own agent as in
//! `session_tools`. With `[sessions] agent_drivers` a start may name a driver; one that cannot run on
//! opencode is refused before anything is made, run or asked; one that can has its own flows, in
//! `sessions::native::opencode_started`.
//! One that names `claude` is asked about by that name, and its reply and `session_list` give it.
//! Without the list an agent starts on its own driver alone.
//!
//! Must not depend on: the app's internals; the rules and their words have their own tests.

use serde_json::{Value, json};

use super::harness::App;
use super::session_tools::{Bridge, FAKE, answer, hosted, runs};
use super::worktrees::{Flow, asks};

/// Calls both start tools with `with` on top, and checks that each is refused with `why`, that nobody
/// is asked, and that no session runs and no worktree is there for it.
fn refused(flow: &Flow, app: &mut App, bridge: &mut Bridge, with: &Value, why: &str) {
    let before = runs(flow).len();
    let place = flow.repo.join(".claude/worktrees/e2e-refused");
    for (tool, mut call) in [
        ("session_start", json!({ "brief": "Fix the parser" })),
        (
            "start_worktree_session",
            json!({ "branch": "e2e-refused", "brief": "Fix the parser" }),
        ),
    ] {
        for (key, value) in with.as_object().unwrap() {
            call[key] = value.clone();
        }
        let (said, error) = bridge.tool(tool, call);
        assert!(error, "{tool} {with}: {said}");
        let said = said.to_string().replace("\\\"", "\"");
        assert!(said.contains(why), "{tool} {with}: {said}");
        assert!(asks(&app.state()).is_none(), "{tool} {with}: it asked");
        assert!(!place.exists(), "{tool} {with}: a worktree was made");
        assert_eq!(runs(flow).len(), before, "{tool} {with}: it ran");
    }
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_start_names_its_driver_and_one_opencode_cannot_run_is_refused() {
    let listed = "agent_drivers = [\"claude\", \"opencode\"]\n";
    let flow = Flow::with_fake("start-drivers", listed, FAKE);
    let (mut app, mut bridge) = hosted(&flow);
    for (with, why) in [
        (json!({ "driver": "gemini" }), "\"driver\" must be"),
        (
            json!({ "driver": "opencode", "mode": "tui" }),
            "mode \"tui\" is Claude Code's",
        ),
        (
            json!({ "driver": "opencode", "model": "opus" }),
            "is provider/model",
        ),
        (
            json!({ "driver": "opencode", "model": "a/b" }),
            if cfg!(target_os = "macos") {
                "starts sessions in a terminal ([sessions] mode)"
            } else {
                "run on a Mac only"
            },
        ),
    ] {
        refused(&flow, &mut app, &mut bridge, &with, why);
    }

    let id = bridge.call(
        "session_start",
        json!({ "name": "e2e-named", "driver": "claude", "brief": "Fix the parser" }),
    );
    let question = answer(&mut app, &bridge, "y");
    assert!(question.contains("Driver: claude."), "{question}");
    let (started, error) = bridge.result(id);
    assert!(!error, "{started}");
    assert_eq!(started["driver"], "claude", "{started}");
    let (listed, error) = bridge.tool("session_list", json!({}));
    assert!(!error, "{listed}");
    let sessions = listed["sessions"].as_array().unwrap();
    assert_eq!(sessions.len(), 2, "{listed}");
    assert!(sessions.iter().all(|s| s["driver"] == "claude"), "{listed}");

    // One that names none is asked about as before.
    let id = bridge.call("session_start", json!({ "brief": "Fix the lexer" }));
    let question = answer(&mut app, &bridge, "n");
    assert!(!question.contains("Driver:"), "{question}");
    assert!(bridge.result(id).1);
    flow.exit_with(0);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_agent_starts_on_what_the_person_lists_alone() {
    let flow = Flow::with_fake("start-drivers-own", "", FAKE);
    let (mut app, mut bridge) = hosted(&flow);
    let why = "does not let agents start sessions on opencode ([sessions] agent_drivers)";
    refused(
        &flow,
        &mut app,
        &mut bridge,
        &json!({ "driver": "opencode" }),
        why,
    );
    flow.exit_with(0);

    let listed = "agent_drivers = [\"opencode\"]\n";
    let flow = Flow::with_fake("start-drivers-other", listed, FAKE);
    let (mut app, mut bridge) = hosted(&flow);
    let why = "you run on claude, and the person's configuration does not let agents start sessions on it: name a \"driver\", \"opencode\"";
    refused(&flow, &mut app, &mut bridge, &json!({}), why);
    flow.exit_with(0);
}
