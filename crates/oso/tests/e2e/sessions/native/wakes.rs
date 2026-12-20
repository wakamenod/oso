//! A native worker's turn end wakes its space's native orchestrator (ADR 0302, step 2a), with
//! one fake `claude` and no real one: the space's orchestrator runs natively in the space's
//! directory, as `answers` has it, and logs each message oso writes to its standard input; the
//! worker it starts runs natively in a worktree and ends its turn when the flow says, after a
//! `SendMessage` to the orchestrator. The orchestrator's input gets exactly one wake, oso's own
//! note, and only after the person's queued message went; with `[sessions] wakes = false` it
//! gets none.
//!
//! Must not depend on: the app's internals, or what the rules decide, which have their own
//! tests. Driven by the control socket and the fakes alone; no real key event is posted.

use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::json;

use super::super::super::session_tools::{Bridge, answer as agent_answer, run_in};
use super::super::super::spaces::{PrivateRoot, answer as reply_with, space};
use super::super::super::worktrees::{DEADLINE, Flow, keys};
use super::{in_composer, joined};

/// The fake. Asked to name a space, it does as every fake does (`worktrees::NAMING`). It logs
/// where it runs and its arguments to `run.PID`, as `session_tools::FAKE` does. In a worktree it
/// is the worker: past its brief, once the flow writes `work`, it calls `SendMessage` to
/// `fix-login`, which goes, and ends its turn after 4 s. Else it is the orchestrator: it runs the
/// script the flow writes to `bridge.PID` as its child, its stdin the FIFO `in.PID`, as
/// `session_tools::FAKE` does, with `exec`, as oso checks that a bridge's parent is the session's
/// process. It writes each user message oso sends it to `orch.N`, `N` from 1, replays it, and
/// ends its turn once no `busy` file is there. Each waits for `go` to exit.
pub(super) const FAKE: &str = r#"#!/bin/sh
dir='DIR'
printf '%s\0' "$(pwd -P)" "$@" > "$dir/tmp.$$"
mkfifo "$dir/in.$$"
mv "$dir/tmp.$$" "$dir/run.$$"
case "$(pwd -P)" in
*/.claude/worktrees/*)
  while IFS= read -r first; do
    case "$first" in *'"control_request"'*) ;; *) break ;; esac
  done
  while [ ! -f "$dir/work" ]; do [ -d "$dir" ] || exit 0; sleep 0.1; done
  printf '{"type":"assistant","message":{"id":"w1","content":[{"type":"tool_use","id":"s1","name":"SendMessage","input":{"to":"fix-login","message":"done"}}]}}\n'
  printf '{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"s1","content":"sent"}]}}\n'
  printf '{"type":"result","subtype":"success","duration_ms":4000}\n'
  ;;
*)
  (
    while [ ! -f "$dir/bridge.$$" ]; do
      [ -d "$dir" ] || exit 0
      [ -f "$dir/go" ] && exit 0
      sleep 0.1
    done
    exec sh "$dir/bridge.$$" < "$dir/in.$$" > "$dir/out.$$" 2> "$dir/err.$$"
  ) &
  n=0
  while IFS= read -r line; do
    case "$line" in *'"type":"user"'*) ;; *) continue ;; esac
    n=$((n+1))
    printf '%s\n' "$line" > "$dir/orch.tmp"
    mv "$dir/orch.tmp" "$dir/orch.$n"
    printf '%s\n' "$line" | sed 's/"type":"user"/"isReplay":true,"type":"user"/'
    while [ -f "$dir/busy" ]; do [ -d "$dir" ] || exit 0; sleep 0.1; done
    printf '{"type":"result","subtype":"success","duration_ms":10}\n'
  done
  ;;
esac
while [ ! -f "$dir/go" ]; do [ -d "$dir" ] || exit 0; sleep 0.1; done
exit 0
"#;

/// The worker's name.
pub(super) const WORKER: &str = "proj";
/// The orchestrator's transcript.
pub(super) const ORCHESTRATOR: &str = "*claude: fix-login*";
/// The start only oso's wake has.
const HEADER: &str = "[oso] Workers of this space changed state.";

/// The messages the orchestrator was sent so far, oldest first, as its fake logged them.
pub(super) fn sent(flow: &Flow) -> Vec<String> {
    (1..)
        .map(|n| flow.scratch.path().join(format!("orch.{n}")))
        .map_while(|path| fs::read_to_string(path).ok())
        .collect()
}

/// The orchestrator's messages, once there are `count`.
pub(super) fn sent_until(flow: &Flow, count: usize) -> Vec<String> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let sent = sent(flow);
        if sent.len() >= count {
            return sent;
        }
        assert!(Instant::now() < deadline, "only {sent:?} were sent");
        thread::sleep(Duration::from_millis(100));
    }
}

/// Selects buffer `name`.
pub(super) fn select(app: &mut crate::harness::App, name: &str) {
    app.send_keys("C-x b");
    app.send_keys(&keys(name));
    app.send_keys("RET");
    app.wait_for(name, |state| state["buffer"]["name"] == name);
}

/// Sends `message` from the orchestrator's composer: as its turn runs, it is queued.
fn compose(app: &mut crate::harness::App, message: &str) {
    select(app, ORCHESTRATOR);
    app.send_keys("i");
    app.wait_for("the composer", in_composer);
    app.send_keys(&keys(message));
    app.send_keys("C-c C-c");
    app.send_keys("C-c C-o");
}

/// The orchestrator's transcript, once it holds `wanted`.
pub(super) fn shows(app: &mut crate::harness::App, wanted: &str) -> String {
    let state = app.wait_for(wanted, |state| {
        state["buffer"]["name"] == ORCHESTRATOR && joined(state).contains(wanted)
    });
    joined(&state)
}

/// A flow whose config, with `sessions` in its `[sessions]` table, runs sessions natively.
fn flow(test: &str, spaces: &PrivateRoot, sessions: &str) -> Flow {
    flow_of(test, spaces, sessions, FAKE)
}

/// As [`flow`], with the fake `fake`.
pub(super) fn flow_of(test: &str, spaces: &PrivateRoot, sessions: &str, fake: &str) -> Flow {
    let config = format!("\n[spaces]\nroot = \"{}\"\n", spaces.0.display());
    let flow = Flow::with_fake(test, &config, fake);
    let file = flow.scratch.path().join("config.toml");
    let written = fs::read_to_string(&file).unwrap();
    fs::write(&file, written.replace("mode = \"tui\"\n", sessions)).unwrap();
    flow
}

/// The space `fix-login` of the flow's repository, its orchestrator running natively in its
/// directory, and its worker `proj`, started natively in a worktree: the instance and the
/// orchestrator's bridge.
pub(super) fn orchestrated(flow: &Flow, spaces: &PrivateRoot) -> (crate::harness::App, Bridge) {
    let (mut app, _) = flow.start();
    app.send_keys("C-c a O");
    reply_with(&mut app, "Describe the space:", "Fix login");
    app.wait_for("the space's directory", |state| {
        space(state, "fix-login").is_some_and(|s| s["directory"].is_string())
    });
    let run = run_in(flow, &spaces.0.join("fix-login"));
    assert_eq!(run.args.first().map(String::as_str), Some("-p"), "native");
    let bridge = Bridge::start(flow, &run);
    (app, bridge)
}

/// Starts the worker, on the person's `y`, with the rule `end`, as a turn that ended well
/// wakes no one by the default `failure` (ADR 0302, as amended).
pub(super) fn start_worker(flow: &Flow, app: &mut crate::harness::App, bridge: &mut Bridge) {
    let call = json!({
        "branch": "fix/login", "brief": "Fix the login error.", "repo": "repo", "name": WORKER,
        "wake": "end",
    });
    let id = bridge.call("start_worktree_session", call);
    agent_answer(app, bridge, "y");
    let (started, error) = bridge.result(id);
    assert!(!error, "{started}");
    let worker = run_in(flow, &worktree(&flow.repo));
    assert_eq!(
        worker.args.first().map(String::as_str),
        Some("-p"),
        "native"
    );
}

/// The worktree the worker runs in, once there is one.
fn worktree(repo: &Path) -> PathBuf {
    fs::read_dir(repo.join(".claude/worktrees"))
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .next()
        .expect("the worker's worktree")
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_workers_end_wakes_its_orchestrator_once_after_the_persons_message() {
    let spaces = PrivateRoot::new("native-wakes");
    let flow = flow("native-wakes", &spaces, "");
    let (mut app, mut bridge) = orchestrated(&flow, &spaces);

    // The orchestrator's turn runs, at the person's message, until the flow ends it.
    flow.scratch.write("busy", b"");
    compose(&mut app, "First");
    assert!(sent_until(&flow, 1)[0].contains("First"));
    start_worker(&flow, &mut app, &mut bridge);

    // The worker ends its turn: oso's wake waits, after the turn, under the queue.
    flow.scratch.write("work", b"");
    select(&mut app, ORCHESTRATOR);
    shows(&mut app, "Woken by oso");
    // The person's message is queued, before it.
    compose(&mut app, "Second");
    shows(&mut app, "Queued (1)");
    assert_eq!(sent(&flow).len(), 1, "nothing more while the turn runs");

    // The turn ends: the person's message goes, then, once its turn ended, the wake alone.
    fs::remove_file(flow.scratch.path().join("busy")).unwrap();
    let sent = sent_until(&flow, 3);
    assert!(
        sent[1].contains("Second") && !sent[1].contains(HEADER),
        "{sent:?}"
    );
    assert!(sent[2].contains(HEADER), "{sent:?}");
    assert!(
        sent[2].contains("proj: turn ended after 4s; it sent you a SendMessage this turn"),
        "{sent:?}"
    );
    thread::sleep(Duration::from_secs(2));
    assert_eq!(self::sent(&flow).len(), 3, "exactly one wake");
    // Its row is oso's, folded, never the person's prompt.
    let transcript = shows(&mut app, "▸ Woken by oso · ");
    assert!(!transcript.contains(&format!("〉{HEADER}")), "{transcript}");

    flow.scratch.write("go", b"0");
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn no_wake_goes_while_wakes_are_off() {
    let spaces = PrivateRoot::new("native-wakes-off");
    let flow = flow("native-wakes-off", &spaces, "wakes = false\n");
    let (mut app, mut bridge) = orchestrated(&flow, &spaces);
    start_worker(&flow, &mut app, &mut bridge);

    // The worker ends its turn, which oso reads, and the idle orchestrator is sent nothing.
    flow.scratch.write("work", b"");
    let transcript = format!("*claude: {WORKER}*");
    select(&mut app, &transcript);
    app.wait_for("the worker's SendMessage", |state| {
        state["buffer"]["name"] == transcript.as_str() && joined(state).contains("SendMessage")
    });
    thread::sleep(Duration::from_secs(3));
    assert_eq!(sent(&flow), Vec::<String>::new());

    flow.scratch.write("go", b"0");
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}
