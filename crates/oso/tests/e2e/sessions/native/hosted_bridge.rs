//! A native session's bridge through its host's crash (ADR 0312, section 7, step 7a): the fake's
//! `oso mcp`, its child as Claude Code's is, has a call answered before oso crashes; a call while
//! no oso runs fails, and is not said to have maybe run; once the next oso on the same state
//! directory has taken the session over from its host, the bridge finds it through the follows
//! record and its call is answered there, no one asked.
//!
//! Must not depend on: the app's internals; this drives real instances over their sockets.

use std::fs;
use std::time::Duration;

use serde_json::json;

use super::super::super::session_tools::{Bridge, Run};
use super::hosted::{self, Hosted, gone_within, show_session, shows};

/// The hosted fake, which runs the bridge the flow writes as `bridge.PID`, as its child,
/// reading the FIFO `in.PID` and writing `out.PID` and `err.PID`, as `session_tools`'s fake
/// does. The thread that waits for it becomes it (`exec`): oso lets in only a bridge whose
/// parent is the session's process.
fn fake() -> String {
    let bridge = r#"mkfifo "$dir/in.$$"
(
  while [ ! -f "$dir/bridge.$$" ]; do sleep 0.1; done
  exec sh "$dir/bridge.$$" < "$dir/in.$$" > "$dir/out.$$" 2> "$dir/err.$$"
) &
while IFS= read -r line; do"#;
    let fake = hosted::FAKE.replacen("while IFS= read -r line; do", bridge, 1);
    assert_ne!(fake, hosted::FAKE, "the fake runs a bridge");
    fake
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_call_while_no_oso_runs_fails_and_the_next_oso_answers_the_bridge() {
    let hosted = Hosted::with("hosted-bridge", &fake());
    let mut first = hosted.start(&[]);
    let pid = hosted.start_turn(&mut first);
    hosted.go();
    shows(&mut first, "Second half.");
    let run = hosted.flow.wait_for_file("run.1");
    let run = Run {
        pid: pid.to_string(),
        cwd: fs::canonicalize(&hosted.flow.project).unwrap(),
        args: (run.lines())
            .filter_map(|line| line.strip_prefix("arg "))
            .map(str::to_owned)
            .collect(),
    };
    let mut bridge = Bridge::start_in(hosted.flow.scratch.path(), &run);
    let (listed, error) = bridge.tool_when_free("session_list", &json!({}));
    assert!(!error, "before the crash: {listed}");
    first.crash();

    // No restart is likely: the call is not held, and it did not run.
    let (said, error) = bridge.tool("session_list", json!({}));
    assert!(error, "with no oso: {said}");
    assert!(!said.to_string().contains("outcome unknown"), "{said}");

    // Taken over, the session's bridge reaches the next oso, which asks no one.
    let mut next = hosted.start(&[]);
    show_session(&mut next);
    shows(&mut next, "Kept running while oso was not");
    let (listed, error) = bridge.tool_when_free("session_list", &json!({}));
    assert!(!error, "after the attach: {listed}");
    let state = next.state();
    assert!(
        state["prompts"].as_array().is_none_or(Vec::is_empty),
        "the person was asked: {}",
        state["prompts"]
    );
    assert!(
        state["request"].is_null(),
        "a request: {}",
        state["request"]
    );
    assert!(!gone_within(pid, Duration::ZERO), "its claude {pid} ended");
    assert!(!hosted.started_again(), "a second process");
    let _ = next.exchange("exit", None);
}
