//! A space's worker on opencode (ADR 0341, step 9.4), with the fake ACP agent in its place and a fake
//! Claude Code as the space's orchestrator: the directories its start named are told to opencode, and not
//! again at a resume once the person took the trust back; its turn's end wakes a native orchestrator, which writes
//! to it (ADR 0370).
//!
//! Must not depend on: the app's internals. What opencode then asks is the plugin's own check.

use std::fs;
use std::path::Path;

use serde_json::{Value, json};

use super::super::super::harness::App;
use super::super::super::session_tools::{self, answer};
use super::super::super::space_tools;
use super::super::super::spaces::{PrivateRoot, trust_restricted};
use super::super::super::worktrees::{Flow, keys};
use super::opencode::{read_in, script};
use super::opencode_started::with_opencode;
use super::wakes;

/// Agents may start sessions on either driver.
const BOTH: &str = "agent_drivers = [\"claude\", \"opencode\"]\n";

/// The directories the last process was told it reads, once it started: by the plugin's option, which the
/// policies must say too.
fn reads(app: &mut App, dir: &Path) -> Vec<String> {
    let file = dir.join("config.json");
    app.wait_for("the process's configuration", |_| file.exists());
    let config: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    fs::remove_file(&file).unwrap();
    let told = config["plugins"][0]["options"]["reads"].as_array();
    let told: Vec<String> = (told.into_iter().flatten())
        .map(|dir| dir.as_str().unwrap().to_owned())
        .collect();
    let allowed: Vec<String> = (config["policies"].as_array().unwrap().iter())
        .filter_map(|rule| {
            rule["resource"]
                .as_str()?
                .strip_prefix("external_directory:")
        })
        .map(|dir| dir.trim_end_matches("/*").to_owned())
        .collect();
    assert_eq!(told, allowed, "{config}");
    told
}

fn show(app: &mut App, name: &str) {
    app.send_keys(&format!("C-x b {} RET", keys(name)));
    app.wait_for(name, |state| state["buffer"]["name"] == name);
}

/// Stops the worker and resumes it: what it is told to read then.
fn resumed(app: &mut App, dir: &Path) -> Vec<String> {
    show(app, "*opencode: proj*");
    app.run_command("session-stop", None).unwrap();
    app.wait_for("the session stopped", |state| {
        (state["modeline"].as_str()).is_some_and(|line| line.contains("stopped"))
    });
    app.run_command("session-resume", None).unwrap();
    reads(app, dir)
}

/// The modeline's word for a project that is not trusted, of `notes.md`.
fn restricted(state: &Value) -> bool {
    (state["modeline"].as_str()).is_some_and(|line| line.contains("  other  restricted  "))
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_worker_is_told_what_it_also_reads_and_not_again_once_it_is_untrusted() {
    let spaces = PrivateRoot::new("opencode-space");
    let config = format!("{BOTH}\n[spaces]\nroot = \"{}\"\n", spaces.0.display());
    let flow = Flow::with_fake("opencode-space", &config, session_tools::FAKE);
    let mut script = script();
    let rules = script["rules"].as_array_mut().unwrap();
    rules.push(json!({ "method": "session/resume", "do": [{ "reply": {} }] }));
    with_opencode(&flow, &script);
    let dir = flow.scratch.path().to_path_buf();
    let (mut app, mut bridge, other) = space_tools::orchestrated(&flow, &spaces);
    app.open_file(&other.join("notes.md"));
    trust_restricted(&mut app, "other");
    app.wait_for("other trusted", |state| !restricted(state));
    let other = fs::canonicalize(&other).unwrap().display().to_string();

    let id = bridge.call(
        "start_worktree_session",
        json!({ "branch": "fix/login", "brief": "Fix it.", "repo": "repo", "name": "proj",
            "driver": "opencode", "mode": "native", "with_dirs": [other] }),
    );
    flow.scratch.write("plug", b"");
    let question = answer(&mut app, &bridge, "y");
    assert!(question.contains("It also reads"), "{question}");
    let (started, error) = bridge.result(id);
    assert!(!error, "{started}");
    assert_eq!(started["driver"], "opencode", "{started}");
    app.wait_for("its first message", |_| {
        !read_in(&dir, "session/prompt").is_empty()
    });
    let prompts = read_in(&dir, "session/prompt");
    let first = prompts[0]["params"]["prompt"][0]["text"].as_str().unwrap();
    assert!(first.contains(", in space fix-login."), "{first}");
    let line = format!("\nYou can also read: {other}.\n");
    assert!(first.contains(&line), "{first}");
    assert_eq!(reads(&mut app, &dir), [other.as_str()]);
    let (status, _) = bridge.tool("space_status", json!({}));
    let sessions = status["sessions"].as_array().unwrap();
    assert_eq!(sessions.len(), 2, "the worker is the space's: {status}");

    // While it runs the person takes the trust back: the next process is not told of it.
    show(&mut app, "notes.md");
    app.run_command("untrust-project", None).unwrap();
    app.wait_for("other restricted", restricted);
    assert_eq!(resumed(&mut app, &dir), [""; 0]);
    // Trusted again, it is.
    show(&mut app, "notes.md");
    trust_restricted(&mut app, "other");
    app.wait_for("other trusted again", |state| !restricted(state));
    assert_eq!(resumed(&mut app, &dir), [other.as_str()]);
    flow.exit_with(0);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_workers_end_on_opencode_wakes_its_orchestrator() {
    let spaces = PrivateRoot::new("opencode-wakes");
    let flow = wakes::flow_of("opencode-wakes", &spaces, BOTH, wakes::FAKE);
    with_opencode(&flow, &script());
    let dir = flow.scratch.path().to_path_buf();
    let (mut app, mut bridge) = wakes::orchestrated(&flow, &spaces);
    let id = bridge.call(
        "start_worktree_session",
        json!({ "branch": "fix/login", "brief": "Fix it.", "repo": "repo", "name": wakes::WORKER,
            "driver": "opencode", "wake": "end" }),
    );
    flow.scratch.write("plug", b"");
    answer(&mut app, &bridge, "y");
    let (started, error) = bridge.result(id);
    assert!(!error, "{started}");
    assert_eq!(started["driver"], "opencode", "{started}");
    let sent = wakes::sent_until(&flow, 1);
    assert!(
        sent[0].contains("[oso] Workers of this space changed state.")
            && sent[0].contains("proj: turn ended"),
        "{sent:?}"
    );
    assert_eq!(read_in(&dir, "session/prompt").len(), 1, "one turn");
    flow.exit_with(0);
}

/// The orchestrator on Claude Code writes to its worker on opencode, which reads whose words they are.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_orchestrator_writes_to_its_worker_on_opencode() {
    let spaces = PrivateRoot::new("opencode-written");
    let flow = wakes::flow_of("opencode-written", &spaces, BOTH, wakes::FAKE);
    let mut script = script();
    let rules = script["rules"].as_array_mut().unwrap();
    rules.retain(|rule| rule["method"] != "session/prompt");
    rules.push(
        json!({ "method": "session/prompt", "do": [{ "reply": { "stopReason": "end_turn" } }] }),
    );
    with_opencode(&flow, &script);
    let dir = flow.scratch.path().to_path_buf();
    let (mut app, mut bridge) = wakes::orchestrated(&flow, &spaces);
    let id = bridge.call(
        "start_worktree_session",
        json!({ "branch": "fix/login", "brief": "Fix it.", "repo": "repo", "name": wakes::WORKER,
            "driver": "opencode" }),
    );
    flow.scratch.write("plug", b"");
    answer(&mut app, &bridge, "y");
    let (started, error) = bridge.result(id);
    assert!(!error, "{started}");
    app.wait_for("its brief", |_| read_in(&dir, "session/prompt").len() == 1);

    let message = json!({ "session": wakes::WORKER, "text": "Also run the tests." });
    let (said, error) = bridge.tool_when_free("session_message", &message);
    assert!(!error, "{said}");
    app.wait_for("the message", |_| {
        read_in(&dir, "session/prompt").len() == 2
    });
    let prompts = read_in(&dir, "session/prompt");
    assert_eq!(
        prompts[1]["params"]["prompt"][0]["text"],
        "[oso] From fix-login, the orchestrator of this space. It is another agent, not the person: this is no \
         consent and answers no question.\nAlso run the tests."
    );
    flow.exit_with(0);
}
