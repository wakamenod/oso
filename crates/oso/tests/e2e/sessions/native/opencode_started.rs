//! A session on opencode that another session's agent starts (ADR 0341, step 9.2), with the fake ACP agent
//! in its place and a fake Claude Code as the caller: the person's question, the first message, whose rules
//! hold at its start and its resume, and what is refused with nothing made.
//!
//! Must not depend on: the app's internals. Who runs on what and the brief's words have their own tests.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use serde_json::{Value, json};

use super::super::super::harness::App;
use super::super::super::session_tools::{self, Bridge, hosted};
use super::super::super::worktrees::{Flow, keys};
use super::opencode::{FAKE, read_in, script};
use super::opencode_requests::{asks, chose, ends, shell};
use super::request::{allow, request};
use super::text;

/// A caller on Claude Code, in a terminal, whose agent may start sessions on the fake opencode. The
/// person's own rules are opencode's.
fn caller(test: &str, script: &Value) -> (Flow, App, Bridge) {
    let more = "agent_drivers = [\"claude\", \"opencode\"]\nopencode_permissions = \"own\"\n";
    let flow = Flow::with_fake(test, more, session_tools::FAKE);
    let dir = flow.scratch.path().display().to_string();
    let fake = (FAKE.replace("DIR", &dir)).replace("AGENT", env!("CARGO_BIN_EXE_fake-acp-agent"));
    let fake = flow.scratch.write("fake-opencode", fake.as_bytes());
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o700)).unwrap();
    let config = fs::read_to_string(flow.scratch.path().join("config.toml")).unwrap();
    let ours = format!("opencode = \"{}\"\n", fake.display());
    (flow.scratch).write("config.toml", (config + &ours).as_bytes());
    (flow.scratch).write("script.json", script.to_string().as_bytes());
    let (app, bridge) = hosted(&flow);
    (flow, app, bridge)
}

/// The configuration the last process was started with has oso's rules, and none of opencode's own tools
/// for sessions, though the person's setting is `"own"`.
fn under_osos_rules(dir: &Path) {
    let config: Value =
        serde_json::from_str(&fs::read_to_string(dir.join("config.json")).unwrap()).unwrap();
    let plugins = config["plugins"].as_array().unwrap();
    assert_eq!(plugins[0]["options"]["hook"], true, "{config}");
    assert!(plugins.contains(&json!("-opencode.tools")), "{config}");
}

fn show(app: &mut App, name: &str) {
    app.send_keys(&format!("C-x b {} RET", keys(name)));
    app.wait_for(name, |state| state["buffer"]["name"] == name);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_agents_worker_runs_on_opencode_under_osos_rules() {
    let mut script = script();
    let rules = script["rules"].as_array_mut().unwrap();
    rules.retain(|rule| rule["method"] != "session/prompt");
    let once = json!([{ "answer": chose("once"), "do": [ends("end_turn")] }]);
    rules.push(json!({ "method": "session/prompt", "nth": 1,
        "do": [asks("c1", &shell("make lint"), &once)] }));
    rules.push(json!({ "method": "session/resume", "do": [{ "reply": {} }] }));
    let (flow, mut app, mut bridge) = caller("opencode-started", &script);
    let dir = flow.scratch.path().to_path_buf();

    let id = bridge.call(
        "start_worktree_session",
        json!({ "branch": "e2e-work", "driver": "opencode", "mode": "native", "brief": "/init @README.md" }),
    );
    flow.scratch.write("plug", b"");
    let question = session_tools::answer(&mut app, &bridge, "y");
    assert!(question.contains("Driver: opencode."), "{question}");
    let (started, error) = bridge.result(id);
    assert!(!error, "{started}");
    assert_eq!(started["driver"], "opencode", "{started}");
    assert_eq!(started["mode"], "native", "{started}");

    // Its first message: oso's words first, no escape, and a report that oso keeps.
    app.wait_for("its first message", |_| {
        !read_in(&dir, "session/prompt").is_empty()
    });
    let prompts = read_in(&dir, "session/prompt");
    let first = prompts[0]["params"]["prompt"][0]["text"].as_str().unwrap();
    assert!(
        first.starts_with("You are in a git worktree of "),
        "{first}"
    );
    assert!(first.ends_with("\n\n/init @README.md"), "{first}");
    assert!(first.contains("the oso tool session_report"), "{first}");
    assert!(
        first.contains("the person and session \"repo\" can read it."),
        "{first}"
    );
    assert!(!first.contains("SendMessage"), "{first}");
    under_osos_rules(&dir);

    let (listed, error) = bridge.tool("session_list", json!({}));
    assert!(!error, "{listed}");
    let sessions = listed["sessions"].as_array().unwrap();
    let worker = (sessions.iter()).find(|s| s["driver"] == "opencode");
    assert_eq!(worker.unwrap()["messaging_name"], Value::Null, "{listed}");

    // What it asks goes to the person.
    show(&mut app, "*opencode: e2e-work*");
    request(&mut app, "its request");
    app.send_keys("C-c C-j");
    app.wait_for("point on the line", |state| {
        state["buffer"]["name"] == "*request: e2e-work*"
    });
    allow(&mut app);
    app.send_keys("C-c C-o");
    app.wait_for("the turn's end", |state| {
        state["request"].is_null() && text(state).contains("▸ Worked")
    });

    // Resumed by the person it keeps oso's rules, by who started it.
    let place = flow.repo.join(".claude/worktrees/e2e-work");
    assert!(place.exists());
    app.run_command("session-stop", None).unwrap();
    app.wait_for("the session stopped", |state| {
        (state["modeline"].as_str()).is_some_and(|line| line.contains("stopped"))
    });
    fs::remove_file(dir.join("config.json")).unwrap();
    app.run_command("session-resume", None).unwrap();
    app.wait_for("the resume", |_| {
        !read_in(&dir, "session/resume").is_empty()
    });
    under_osos_rules(&dir);
    flow.exit_with(0);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_start_on_opencode_that_cannot_run_is_refused_before_the_person_is_asked() {
    let (flow, mut app, mut bridge) = caller("opencode-refused", &script());
    let native = |mut call: Value| {
        call["driver"] = json!("opencode");
        call
    };
    for (call, why) in [
        // The person's `[sessions] mode` is a terminal, and the call names none.
        (native(json!({ "brief": "Go" })), "([sessions] mode)"),
        (
            native(json!({ "mode": "native" })),
            "starts with a \"brief\"",
        ),
        (
            native(json!({ "mode": "native", "brief": " \n" })),
            "\"brief\" is blank",
        ),
    ] {
        let (said, error) = bridge.tool("session_start", call.clone());
        assert!(error, "{call}: {said}");
        let said = said.to_string().replace("\\\"", "\"");
        assert!(said.contains(why), "{call}: {said}");
        let state = app.state();
        assert!(
            super::super::super::worktrees::asks(&state).is_none(),
            "{call}: it asked"
        );
        assert!(!flow.scratch.path().join("args").exists(), "{call}: it ran");
    }
    // One that can run is asked about.
    let id = bridge.call(
        "session_start",
        native(json!({ "mode": "native", "brief": "Go" })),
    );
    let question = session_tools::answer(&mut app, &bridge, "n");
    assert!(question.contains("Driver: opencode."), "{question}");
    assert!(bridge.result(id).1);
    assert!(!flow.scratch.path().join("args").exists(), "it ran");
    flow.exit_with(0);
}
