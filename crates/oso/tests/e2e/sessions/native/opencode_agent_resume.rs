//! A space's orchestrator resumes a stopped session on opencode (ADR 0341, step 9.3), with the fake ACP agent in
//! its place and a fake Claude Code as the orchestrator: nothing is sent to it, one that is archived comes back
//! first, one under opencode's own rules always asks, and one the person lets no agent use is refused.
//!
//! Must not depend on: the app's internals. What a resume refuses otherwise has its own tests.

use std::fs;
use std::path::Path;

use serde_json::{Value, json};

use super::super::super::harness::App;
use super::super::super::session_tools::{Bridge, answer};
use super::super::super::spaces::PrivateRoot;
use super::super::super::worktrees::{Flow, asks, keys};
use super::opencode::{read_in, script};
use super::opencode_resume::load;
use super::opencode_started::with_opencode;
use super::wakes::{self, ORCHESTRATOR, select};

const WORK: &str = "*opencode: e2e-work*";

/// A native orchestrator, under `sessions` in `[sessions]`, whose agent asks nobody where it need not, and a
/// fake opencode whose conversation resumes and loads.
fn orchestrated(test: &str, spaces: &PrivateRoot, sessions: &str) -> (Flow, App, Bridge) {
    let sessions = format!("agents_start_without_asking = true\n{sessions}");
    let flow = wakes::flow_of(test, spaces, &sessions, wakes::FAKE);
    let mut script = script();
    let rules = script["rules"].as_array_mut().unwrap();
    rules.push(json!({ "method": "session/resume", "do": [{ "reply": {} }] }));
    rules.push(load(&json!({ "reply": {} })));
    with_opencode(&flow, &script);
    let (app, bridge) = wakes::orchestrated(&flow, spaces);
    (flow, app, bridge)
}

/// Whether the session on opencode, not the orchestrator, has its turn over.
fn is_idle(state: &Value) -> bool {
    (state["sessions"]["sessions"]
        .as_array()
        .into_iter()
        .flatten())
    .any(|session| session["name"] == "e2e-work" && session["state"] == "idle")
}

/// Whether its buffers are there, told by its composer's, which goes and comes with its transcript.
fn has_buffers(state: &Value) -> bool {
    (state["buffers"].as_array().into_iter().flatten())
        .any(|buffer| buffer["name"] == "*compose: e2e-work*")
}

/// Stops the session on opencode once its first turn is over, and goes back to the orchestrator.
fn stop(app: &mut App, dir: &Path) {
    select(app, WORK);
    app.wait_for("its turn's end", |state| {
        super::text(state).contains("There is one file.") && is_idle(state)
    });
    app.run_command("session-stop", None).unwrap();
    app.wait_for("the session stopped", |state| {
        (state["modeline"].as_str()).is_some_and(|line| line.contains("stopped"))
    });
    select(app, ORCHESTRATOR);
    fs::remove_file(dir.join("config.json")).unwrap();
}

/// The configuration of the process that the resume started.
fn configuration(app: &mut App, dir: &Path) -> Value {
    let file = dir.join("config.json");
    app.wait_for("the process's configuration", |_| file.exists());
    serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap()
}

/// The session the person makes from the repository in the space in front, by `C-c a w`.
fn persons(app: &mut App, flow: &Flow) {
    app.open_file(&flow.repo.join("README.md"));
    app.send_keys("C-c a w");
    app.wait_for("the branch prompt", |state| {
        asks(state).is_some_and(|prompt| prompt.starts_with("Worktree branch"))
    });
    app.send_keys(&format!("{} RET", keys("e2e-work")));
    app.wait_for("*Brief*", |state| state["buffer"]["name"] == "*Brief*");
    app.send_keys(&keys("Work."));
    app.send_keys("C-c C-c");
    flow.scratch.write("plug", b"");
    // A new session of the person's shows its composer, ready to type (ADR 0308).
    app.wait_for("its session's composer", |state| {
        state["buffer"]["name"] == "*compose: e2e-work*"
    });
    app.send_keys("C-c C-o");
    app.wait_for("its session", |state| state["buffer"]["name"] == WORK);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_orchestrator_resumes_its_worker_on_opencode_and_sends_it_nothing() {
    let spaces = PrivateRoot::new("opencode-agent-resume");
    let both = "agent_drivers = [\"claude\", \"opencode\"]\nopencode_permissions = \"own\"\n";
    let (flow, mut app, mut bridge) = orchestrated("opencode-agent-resume", &spaces, both);
    let dir = flow.scratch.path().to_path_buf();
    flow.scratch.write("plug", b"");
    let call = json!({ "branch": "e2e-work", "brief": "Work.", "repo": "repo", "name": "e2e-work",
        "driver": "opencode" });
    let (started, error) = bridge.tool_when_free("start_worktree_session", &call);
    assert!(!error, "{started}");
    assert_eq!(started["asked"], false, "{started}");
    let id = started["session"]["id"].clone();
    stop(&mut app, &dir);

    let work = json!({ "session": "e2e-work" });
    let (resumed, error) = bridge.tool_when_free("session_resume", &work);
    assert!(!error, "{resumed}");
    assert_eq!(resumed["asked"], false, "{resumed}");
    assert_eq!(resumed["driver"], "opencode", "{resumed}");
    assert_eq!(resumed["session"]["id"], id, "{resumed}");
    // Its process starts after the reply: what it was sent is known once it has read the resume.
    app.wait_for("the resume", |_| read_in(&dir, "session/resume").len() == 1);
    assert_eq!(read_in(&dir, "session/prompt"), [Value::Null; 0], "sent");
    // An agent started it: oso's rules, whatever the person's setting is.
    let config = configuration(&mut app, &dir);
    assert_eq!(config["plugins"][0]["options"]["hook"], true, "{config}");
    let (said, error) = bridge.tool_when_free("session_resume", &work);
    assert!(error && said.to_string().contains("runs already"), "{said}");

    // Archived, its buffer closed: it comes back in a new one.
    select(&mut app, WORK);
    app.run_command("session-stop", None).unwrap();
    app.wait_for("stopped again", |state| {
        (state["modeline"].as_str()).is_some_and(|line| line.contains("stopped"))
    });
    select(&mut app, ORCHESTRATOR);
    assert!(has_buffers(&app.state()));
    let (done, error) = bridge.tool_when_free("session_archive", &work);
    assert!(!error, "{done}");
    app.wait_for("its buffers closed", |state| !has_buffers(state));
    let (resumed, error) = bridge.tool_when_free("session_resume", &work);
    assert!(!error, "{resumed}");
    let note = resumed["note"].as_str().unwrap_or_default();
    assert!(note.contains("it was archived"), "{resumed}");
    // Its earlier turns are there again, as opencode has them.
    select(&mut app, WORK);
    app.wait_for("its earlier turns", |state| {
        super::text(state).contains("There was one before.")
    });
    assert_eq!(read_in(&dir, "session/prompt"), [Value::Null; 0], "sent");
    flow.exit_with(0);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_session_under_opencodes_own_rules_is_resumed_only_on_the_persons_word() {
    let spaces = PrivateRoot::new("opencode-own-resume");
    let own = "driver = \"opencode\"\nagent_drivers = [\"claude\", \"opencode\"]\n\
               opencode_permissions = \"own\"\n";
    let (flow, mut app, mut bridge) = orchestrated("opencode-own-resume", &spaces, own);
    let dir = flow.scratch.path().to_path_buf();
    persons(&mut app, &flow);
    stop(&mut app, &dir);

    let work = json!({ "session": "e2e-work" });
    let id = bridge.call_when_free(&mut app, "session_resume", &work);
    let question = answer(&mut app, &bridge, "y");
    assert!(
        question.contains("It runs on opencode. It runs under opencode's own rules."),
        "{question}"
    );
    let (resumed, error) = bridge.result(id);
    assert!(!error, "{resumed}");
    assert_eq!(resumed["asked"], true, "{resumed}");
    let config = configuration(&mut app, &dir);
    assert_eq!(config["plugins"][0]["options"]["hook"], false, "{config}");
    assert_eq!(read_in(&dir, "session/prompt"), [Value::Null; 0], "sent");
    flow.exit_with(0);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_orchestrator_resumes_none_on_opencode_that_the_person_lets_no_agent_use() {
    let spaces = PrivateRoot::new("opencode-unlisted");
    let driver = "driver = \"opencode\"\n";
    let (flow, mut app, mut bridge) = orchestrated("opencode-unlisted", &spaces, driver);
    let dir = flow.scratch.path().to_path_buf();
    persons(&mut app, &flow);
    stop(&mut app, &dir);

    let work = json!({ "session": "e2e-work" });
    let (said, error) = bridge.tool_when_free("session_resume", &work);
    assert!(
        error && said.to_string().contains("[sessions] agent_drivers"),
        "{said}"
    );
    assert_eq!(app.state()["prompts"], json!([]), "nobody was asked");
    assert!(!dir.join("config.json").exists(), "it ran");
    flow.exit_with(0);
}
