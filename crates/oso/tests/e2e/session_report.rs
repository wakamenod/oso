//! A worker's report (ADR 0352, step 4), filed by a worker in Claude Code's own interface and read by the session that
//! started it: a fake `claude`, as `session_tools` has it, which also runs one of the hooks its `--settings` name as
//! its own child. The worker's command comes to oso by that hook alone; oso marks the command in the report, gives the
//! commands to the starter and not to the worker, sees that a file changed since, and after a restart has the report,
//! the commands and the number of changed files from its file.
//!
//! Must not depend on: the app's internals, or what the rules, the record and git's reads decide, which have their own
//! tests. Driven by the control socket and the fake alone; no real key event is posted.

use std::fs;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::harness::App;
use super::session_tools::{Bridge, FAKE, Run, run_in};
use super::worktrees::{DEADLINE, Flow, terminal};

/// The place in [`FAKE`] where it looks for what to run.
const LOOKS: &str = "  sleep 0.1\ndone\n";

/// [`FAKE`], which also runs each script the flow writes to `hook.PID`, and then takes it away.
fn fake() -> String {
    assert_eq!(FAKE.matches(LOOKS).count(), 1);
    let hook = "  if [ -f \"$dir/hook.$$\" ]; then\n    sh \"$dir/hook.$$\"\n    rm -f \"$dir/hook.$$\"\n  fi\n";
    FAKE.replace(LOOKS, &format!("{hook}{LOOKS}"))
}

/// The settings that `run` was started with.
fn settings(run: &Run) -> Value {
    let text = (run.args.iter()).find_map(|arg| arg.strip_prefix("--settings="));
    serde_json::from_str(text.expect("no --settings")).unwrap()
}

/// Has `run` tell oso by its hook that `command` ended well, as Claude Code does.
fn ran(flow: &Flow, run: &Run, command: &str) {
    let hook = settings(run)["hooks"]["PostToolUse"][0]["hooks"][0]["command"].clone();
    let input = json!({
        "hook_event_name": "PostToolUse", "tool_name": "Bash", "tool_use_id": command,
        "cwd": run.cwd, "tool_input": { "command": command },
        "tool_response": { "stdout": "OUTPUT", "interrupted": false },
    });
    let input = (flow.scratch).write("hook-input", input.to_string().as_bytes());
    let script = format!("exec {} < '{}'\n", hook.as_str().unwrap(), input.display());
    let staged = flow.scratch.write("hook.tmp", script.as_bytes());
    let place = flow.scratch.path().join(format!("hook.{}", run.pid));
    fs::rename(staged, &place).unwrap();
    until("the hook ran", || (!place.exists()).then_some(()));
}

fn until<T>(what: &str, mut look: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + DEADLINE;
    loop {
        if let Some(found) = look() {
            return found;
        }
        assert!(Instant::now() < deadline, "never: {what}");
        thread::sleep(Duration::from_millis(100));
    }
}

fn called(bridge: &mut Bridge, tool: &str, arguments: Value) -> Value {
    let (said, error) = bridge.tool_when_free(tool, &arguments);
    assert!(!error, "{tool}: {said}");
    said
}

fn commands(read: &Value) -> Vec<&str> {
    let ran = read["ran"]["commands"].as_array().expect("the commands");
    ran.iter()
        .filter_map(|one| one["command"].as_str())
        .collect()
}

/// The report and the commands as they are in the worker's file under `state`.
fn kept(state: &Path) -> Option<Value> {
    let file = fs::read_dir(state.join("reports")).ok()?.next()?.ok()?;
    serde_json::from_slice(&fs::read(file.path()).ok()?).ok()
}

/// A session, its bridge and the TUI worker it started with no question, with the worker's bridge.
fn started(flow: &Flow) -> (App, Bridge, Run, Bridge) {
    let (mut app, _) = flow.start();
    app.send_keys("C-c a c");
    let run = run_in(flow, &flow.repo);
    app.wait_for("the session's terminal", |state| {
        terminal(state, "*claude: repo*").is_some()
    });
    // The person started this one: no hook of a worker's, and no rule.
    assert!(
        !run.args
            .iter()
            .any(|arg| arg.contains("session_report") || arg.contains("hook ran"))
    );
    let mut starter = Bridge::start(flow, &run);
    let worker = json!({ "branch": "e2e-worker", "brief": "Fix the parser", "mode": "tui" });
    called(&mut starter, "start_worktree_session", worker);
    let worker = run_in(flow, &flow.repo.join(".claude/worktrees/e2e-worker"));
    app.wait_for("the worker's terminal", |state| {
        terminal(state, "*claude: e2e-worker*").is_some_and(|terminal| terminal["running"] == true)
    });
    let bridge = Bridge::start(flow, &worker);
    (app, starter, worker, bridge)
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_workers_report_is_checked_by_oso_and_outlives_a_restart() {
    let config = "agents_start_without_asking = true\n";
    let flow = Flow::with_fake("session-report", config, &fake());
    let (mut app, mut starter, run, mut worker) = started(&flow);
    // On a Mac every session has two tools for devices so too (ADR 0382).
    let mut allowed = vec!["mcp__oso__session_report"];
    if cfg!(target_os = "macos") {
        allowed.extend(["mcp__oso__device_ask", "mcp__oso__device_look"]);
    }
    assert_eq!(settings(&run)["permissions"], json!({ "allow": allowed }));
    fs::write(run.cwd.join("work.txt"), "work\n").unwrap();

    // Before it filed one, what it ran can be read.
    ran(&flow, &run, "just ci");
    let named = json!({ "session": "e2e-worker" });
    let read = called(&mut starter, "session_report_read", named.clone());
    assert_eq!(read["report"], "none filed", "{read}");
    assert_eq!(commands(&read), ["just ci"], "{read}");

    let report = json!({
        "status": "done", "summary": "The parser reads it",
        "commands": [
            { "command": "just ci", "outcome": "passed" },
            { "command": "just e2e", "outcome": "passed" },
        ],
    });
    // The key before the call, as one that allows it, holds it for a second and does not refuse it.
    app.send_keys("C-g");
    let (filed, error) = worker.tool("session_report", report.clone());
    assert!(!error, "{filed}");
    assert_eq!(filed["number"], 1, "{filed}");
    let marks = |said: &Value| {
        let marks = said["oso"]["commands"].as_array().expect("the marks");
        let marks = marks
            .iter()
            .map(|one| one["mark"].as_str().unwrap().to_owned());
        marks.collect::<Vec<_>>()
    };
    assert_eq!(marks(&filed), ["ran, no error", "not seen"], "{filed}");
    assert_eq!(filed["oso"]["files"][0]["path"], "work.txt", "{filed}");
    let (refused, error) = starter.tool_when_free("session_report", &report);
    assert!(error, "no other session started it: {refused}");

    let state = called(&mut starter, "session_state", named.clone());
    assert_eq!(state["report"], json!({ "number": 1, "read": false }));
    let own = called(&mut worker, "session_report_read", named.clone());
    assert!(own.get("ran").is_none(), "{own}");
    let read = called(&mut starter, "session_report_read", named.clone());
    assert_eq!(read["oso"]["since"], "unchanged", "{read}");
    assert_eq!(read["worker"]["summary"], "The parser reads it");
    assert_eq!(read["ran"]["from"], "hooks");
    assert!(!read.to_string().contains("OUTPUT"), "{read}");
    fs::write(run.cwd.join("work.txt"), "more\n").unwrap();
    let read = called(&mut starter, "session_report_read", named.clone());
    assert_eq!(read["oso"]["since"], "changed: 1 file", "{read}");

    until("the file has both", || {
        let kept = kept(&flow.repo.join("state"))?;
        (kept["filed"]["read"] == true && kept["commands"]["count"] == 1).then_some(())
    });
    let mut new = flow.start_for_restart();
    crate::terminal::restart::hand_over(&mut app, &mut new);
    new.wait_for("the carried worker", |state| {
        terminal(state, "*claude: e2e-worker*").is_some_and(|terminal| terminal["running"] == true)
    });
    // The bridges connect again on their next call.
    let read = until("the report after the restart", || {
        let (read, error) = starter.tool("session_report_read", named.clone());
        (!error).then_some(read)
    });
    assert_eq!(read["number"], 1, "{read}");
    assert_eq!(read["oso"]["since"], "changed: 1 file", "{read}");
    assert_eq!(marks(&read), ["ran, no error", "not checkable"], "{read}");
    assert_eq!(read["ran"]["gap"], true, "{read}");
    ran(&flow, &run, "git status");
    let read = called(&mut starter, "session_report_read", named);
    assert_eq!(commands(&read), ["git status", "just ci"], "{read}");
    flow.exit_with(0);
}
