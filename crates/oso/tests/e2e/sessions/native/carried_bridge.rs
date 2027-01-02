//! A carried native session's bridge across a real `oso-restart` (ADR 0281, sections 5 and
//! step 6): the fake's `oso mcp`, its child as Claude Code's is, has a call answered before the
//! restart; a call it makes once the restart has stopped the agent channel is held and answered
//! by the new instance, neither "not executed" nor "outcome unknown"; and its process is still
//! the one carried, so the new instance admits the bridge by the slot carried with it.
//!
//! Must not depend on: the app's internals; this drives real instances over their sockets.

use std::fs;

use serde_json::json;

use super::super::super::harness::{App, sockets};
use super::super::super::session_tools::{Bridge, Run};
use super::carried_streaming::{TURN_FAKE, same_process, under_way_with};

/// [`TURN_FAKE`], which runs the bridge the flow writes as `bridge.PID`, as its child, reading
/// the FIFO `in.PID` and writing `out.PID` and `err.PID`, as `session_tools`'s fake does. The
/// thread that waits for it becomes it (`exec`): oso lets in only a bridge whose parent is the
/// session's process.
pub(super) fn fake() -> String {
    let bridge = r#"mkfifo "$dir/in.$$"
(
  while [ ! -f "$dir/bridge.$$" ]; do sleep 0.1; done
  exec sh "$dir/bridge.$$" < "$dir/in.$$" > "$dir/out.$$" 2> "$dir/err.$$"
) &
while IFS= read -r line; do"#;
    let fake = TURN_FAKE.replacen("while IFS= read -r line; do", bridge, 1);
    assert_ne!(fake, TURN_FAKE, "the fake runs a bridge");
    fake
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_call_in_the_gap_is_held_and_answered_by_the_new_instance() {
    let (flow, mut old, pid, _) = under_way_with("native-carried-bridge", &fake(), &[]);
    flow.scratch.write("go", b"");
    let run = flow.wait_for_file("run.1");
    let args = (run.lines())
        .filter_map(|line| line.strip_prefix("arg "))
        .map(str::to_owned)
        .collect();
    let run = Run {
        pid: pid.to_string(),
        cwd: fs::canonicalize(&flow.project).unwrap(),
        args,
    };
    let mut bridge = Bridge::start_in(flow.scratch.path(), &run);
    let (listed, error) = bridge.tool_when_free("session_list", &json!({}));
    assert!(!error, "before the restart: {listed}");

    // The channel stops as the restart begins: the call waits for the new instance.
    let before = sockets();
    old.run_command("oso-restart", None)
        .expect("oso-restart runs");
    let id = bridge.call("session_list", json!({}));
    let mut new = App::started_by_a_restart(&before);
    assert!(old.wait_for_exit().success(), "the instance going exits");
    new.wait_until_ready();
    let (listed, error) = bridge.result(id);
    assert!(!error, "in the gap: {listed}");
    let said = listed.to_string();
    assert!(!said.contains("not executed"), "{said}");
    assert!(!said.contains("outcome unknown"), "{said}");

    // The next call reaches the new instance too, from the process carried.
    let (listed, error) = bridge.tool_when_free("session_list", &json!({}));
    assert!(!error, "after the restart: {listed}");
    same_process(&flow, pid);
    let _ = new.exchange("exit", None);
}
