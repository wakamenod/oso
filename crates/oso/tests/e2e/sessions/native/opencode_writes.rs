//! A space's orchestrator on opencode and its worker on Claude Code (ADR 0341, step 9.5), with the fakes in their places:
//! the worker's end wakes it with a prompt; it writes to the worker with oso's own tool, which names no file that Claude
//! Code would load; and a worker in a terminal is not written to. A repository trusted while it runs is given to it by a
//! resume, and its successor is told whom it takes over from.
//!
//! Must not depend on: the app's internals. That opencode asks before the tool was measured.

use std::fs;

use serde_json::{Value, json};

use super::super::super::harness::App;
use super::super::super::session_tools::{Bridge, answer};
use super::super::super::spaces::{self, PrivateRoot, space, trust_restricted};
use super::super::super::worktrees::{Flow, asks};
use super::opencode::{read_in, script};
use super::opencode_started::with_opencode;
use super::{tracked, wakes};

/// Agents may start sessions on either driver.
const BOTH: &str = "agent_drivers = [\"claude\", \"opencode\"]\n";

/// Beside the plugin's process, one below the agent runs the server of oso's tools, as opencode's own does.
const SERVER: &str = r#"mkfifo "$dir/in.$$"
printf '%s' "$$" > "$dir/opencode.part"
mv "$dir/opencode.part" "$dir/opencode.pid"
(
  while [ ! -f "$dir/bridge.$$" ]; do [ -d "$dir" ] || exit 0; sleep 0.1; done
  sh "$dir/bridge.$$" < "$dir/in.$$" > "$dir/out.$$" 2> "$dir/err.$$"
  exit 0
) &
exec 'AGENT'"#;

/// A worker on Claude Code that logs each message it is given, says that it took it, ends the turn, and reads on. Each
/// turn but the first ends once the flow says so.
const WORKER: &str = r#"#!/bin/sh
dir='DIR'
case "$1" in -p) ;; *) while [ -d "$dir" ] && [ ! -f "$dir/go" ]; do sleep 0.1; done; exit 0 ;; esac
n=0
while IFS= read -r line; do
  case "$line" in *'"type":"user"'*) ;; *) continue ;; esac
  n=$((n+1))
  printf '%s\n' "$line" > "$dir/worker.part"
  mv "$dir/worker.part" "$dir/worker.$n"
  printf '%s\n' "$line" | sed 's/"type":"user"/"isReplay":true,"type":"user"/'
  while [ "$n" != 1 ] && [ ! -f "$dir/end.$n" ]; do [ -d "$dir" ] || exit 0; sleep 0.1; done
  printf '{"type":"result","subtype":"success","duration_ms":4000}\n'
done
exit 0
"#;

/// The texts of the prompts opencode was given so far.
fn prompts(dir: &std::path::Path) -> Vec<String> {
    let text = |prompt: &Value| {
        prompt["params"]["prompt"][0]["text"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    read_in(dir, "session/prompt").iter().map(text).collect()
}

/// A space `fix-login` whose orchestrator runs on opencode, whose every prompt ends well, with `claude` as the fake Claude Code.
fn begun(test: &str, spaces: &PrivateRoot, claude: &str) -> (Flow, App, Bridge) {
    let flow = wakes::flow_of(test, spaces, BOTH, claude);
    let dir = flow.scratch.path().to_path_buf();
    let file = dir.join("config.toml");
    let driver = "[spaces]\norchestrator-driver = \"opencode\"\n";
    let written = fs::read_to_string(&file).unwrap();
    fs::write(&file, written.replace("[spaces]\n", driver)).unwrap();
    let mut script = script();
    let rules = script["rules"].as_array_mut().unwrap();
    rules.retain(|rule| rule["method"] != "session/prompt");
    rules.push(json!({ "method": "session/resume", "do": [{ "reply": {} }] }));
    rules.push(
        json!({ "method": "session/prompt", "do": [{ "reply": { "stopReason": "end_turn" } }] }),
    );
    with_opencode(&flow, &script);
    let fake = dir.join("fake-opencode");
    let plain = fs::read_to_string(&fake).unwrap();
    let agent = format!("'{}'", env!("CARGO_BIN_EXE_fake-acp-agent"));
    let server = SERVER.replace("'AGENT'", &agent);
    fs::write(&fake, plain.replace(&format!("exec {agent}"), &server)).unwrap();
    flow.scratch.write("plug", b"");

    let (mut app, _) = flow.start();
    app.send_keys("C-c a O");
    spaces::answer(&mut app, "Describe the space:", "Fix login");
    app.wait_for("the orchestrator", |state| {
        space(state, "fix-login").is_some_and(|s| s["orchestrator"].is_string())
            && dir.join("config.json").exists()
            && dir.join("opencode.pid").exists()
    });
    let bridge = Bridge::start_on_opencode(&dir);
    (flow, app, bridge)
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_orchestrator_on_opencode_is_woken_by_a_worker_on_claude_code_and_writes_to_it() {
    let spaces = PrivateRoot::new("opencode-writes");
    let (flow, mut app, mut bridge) = begun("opencode-writes", &spaces, WORKER);
    let dir = flow.scratch.path().to_path_buf();
    let (status, error) = bridge.tool_when_free("space_status", &json!({}));
    assert!(!error, "{status}");
    assert_eq!(status["your_role"], "orchestrator", "{status}");

    let start = |app: &mut App, bridge: &mut Bridge, branch: &str, name: &str, mode: &str| {
        let id = bridge.call(
            "start_worktree_session",
            json!({ "branch": branch, "brief": "Fix it.", "repo": "repo", "name": name,
                "driver": "claude", "mode": mode, "wake": "end" }),
        );
        answer(app, bridge, "y");
        let (started, error) = bridge.result(id);
        assert!(!error, "{started}");
    };
    start(&mut app, &mut bridge, "fix/login", wakes::WORKER, "native");
    app.wait_for("the worker's brief", |_| dir.join("worker.1").exists());
    let brief = fs::read_to_string(dir.join("worker.1")).unwrap();
    assert!(
        brief.contains("such a message begins with [oso] From"),
        "{brief}"
    );
    assert!(!brief.contains("SendMessage"), "{brief}");

    // Its turn's end wakes the orchestrator, by a prompt that says nothing of a tool it has not.
    app.wait_for("the wake", |_| !prompts(&dir).is_empty());
    let wake = prompts(&dir).remove(0);
    assert!(
        wake.starts_with("[oso] Workers of this space changed state."),
        "{wake}"
    );
    assert!(
        wake.contains("proj: turn ended") && !wake.contains("SendMessage"),
        "{wake}"
    );

    let message = |session: &str| json!({ "session": session, "text": "See @README.md first." });
    let (said, error) = bridge.tool_when_free("session_message", &message(wakes::WORKER));
    assert!(!error, "{said}");
    app.wait_for("the message", |_| dir.join("worker.2").exists());
    let given: Value =
        serde_json::from_str(&fs::read_to_string(dir.join("worker.2")).unwrap()).unwrap();
    let given = given["message"]["content"].to_string();
    assert!(
        given.contains("[oso] From fix-login, the orchestrator of this space."),
        "{given}"
    );
    assert!(given.contains(r"See \\@README.md first."), "{given}");

    // Claude Code says that it took the text it was given, and oso knows it for its own: were it another, the turn's end
    // would leave it unknown whether the message was read. Before that end it counts as sent either way.
    let worker = |state: &Value| {
        let all = state["sessions"]["sessions"].as_array();
        all.and_then(|all| all.iter().find(|session| session["name"] == wakes::WORKER))
            .map(|session| session["state"].clone())
    };
    app.wait_for("the message taken", |state| {
        worker(state) == Some(json!("working"))
    });
    flow.scratch.write("end.2", b"");
    app.wait_for("its turn over", |state| {
        worker(state).is_some_and(|state| state != "working")
    });
    let asked = json!({ "session": wakes::WORKER });
    let (state, error) = bridge.tool_when_free("session_state", &asked);
    assert!(!error, "{state}");
    assert_eq!(state["message"], json!({ "state": "sent" }), "{state}");

    start(&mut app, &mut bridge, "fix/other", "other", "tui");
    let (refused, error) = bridge.tool_when_free("session_message", &message("other"));
    assert!(
        error && refused.to_string().contains("in a terminal"),
        "{refused}"
    );
    flow.exit_with(0);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_orchestrator_on_opencode_is_given_a_repository_by_a_resume_and_is_succeeded() {
    let spaces = PrivateRoot::new("opencode-succeeded");
    let (flow, mut app, _bridge) = begun("opencode-succeeded", &spaces, WORKER);
    let dir = flow.scratch.path().to_path_buf();
    let name = "*opencode: fix-login*";
    let repository = fs::canonicalize(&flow.repo).unwrap().display().to_string();
    let file = dir.join("config.json");
    fs::remove_file(&file).unwrap();
    // Only one that was written to has a conversation to resume.
    wakes::compose_in(&mut app, name, "Hello");
    app.wait_for("its turn", |_| prompts(&dir).len() == 1);
    let reads = |app: &mut App| {
        app.wait_for("its next process", |_| file.exists());
        let config: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        fs::remove_file(&file).unwrap();
        config["plugins"][0]["options"]["reads"].clone()
    };
    // It was given the repository as it started: stopped, and resumed without it.
    wakes::select(&mut app, name);
    // `session-stop` asks while the session works, and the message shows before its turn ends.
    app.wait_for("the turn over", |state| tracked(state) != "working");
    app.run_command("session-stop", None).unwrap();
    app.wait_for("the session stopped", |state| tracked(state) == "stopped");
    app.open_file(&flow.repo.join("README.md"));
    app.wait_for("the file", |state| state["buffer"]["name"] == "README.md");
    app.run_command("untrust-project", None).unwrap();
    app.wait_for("the repository restricted", |state| {
        (state["modeline"].as_str()).is_some_and(|line| line.contains("restricted"))
    });
    wakes::select(&mut app, name);
    app.run_command("session-resume", None).unwrap();
    assert_eq!(reads(&mut app), Value::Null);
    app.wait_for("it runs", |state| tracked(state) != "stopped");

    wakes::select(&mut app, "README.md");
    trust_restricted(&mut app, "repo");
    assert_eq!(reads(&mut app), json!([repository]));
    wakes::select(&mut app, name);
    app.wait_for("the row", |state| {
        super::joined(state).contains("Resumed with")
    });

    app.send_keys("C-c a S");
    app.send_keys("O");
    app.wait_for("the question", |state| {
        asks(state).is_some_and(|prompt| prompt.starts_with("No handoff.md"))
    });
    app.send_keys("y");
    // Each process logs what it reads anew.
    app.wait_for("the successor's brief", |_| {
        file.exists() && prompts(&dir).len() == 1
    });
    let brief = prompts(&dir).remove(0);
    assert!(brief.starts_with("You take over"), "{brief}");
    assert!(brief.contains("from session fix-login-was-1"), "{brief}");
    flow.exit_with(0);
}
