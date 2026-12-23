//! Which results of a native session's calls start a read of its space's pull requests: a
//! `Bash` call's that runs `gh pr create`, made in an earlier batch or in the same one.
//!
//! Must not depend on: a window, the worker, a process or `gh`.

use std::path::PathBuf;

use serde_json::{Value, json};

use super::created;
use crate::sessions::driver::claude::wire::parse;
use crate::sessions::driver::event::Event;
use crate::sessions::native::rows::Rows;

fn event(line: &Value) -> Event {
    parse(line.to_string().as_bytes())
}

fn call(id: &str, name: &str, command: &str) -> Event {
    event(
        &json!({"type": "assistant", "message": {"id": format!("m{id}"), "content": [
            {"type": "tool_use", "id": id, "name": name, "input": {"command": command}},
        ]}}),
    )
}

fn result(id: &str) -> Event {
    event(&json!({"type": "user", "message": {"content": [
        {"type": "tool_result", "tool_use_id": id, "content": "https://github.com/o/r/pull/9"},
    ]}}))
}

#[test]
fn a_bash_call_s_result_that_ran_gh_pr_create_starts_a_read() {
    let mut rows = Rows::new(PathBuf::from("/r"));
    let _ = rows.apply(call(
        "a",
        "Bash",
        "git push -u origin HEAD && gh pr create --fill",
    ));
    assert!(created(&rows, &[result("a")]), "made in an earlier batch");
    let fresh = Rows::new(PathBuf::from("/r"));
    let batch = [call("b", "Bash", "gh pr create --draft"), result("b")];
    assert!(created(&fresh, &batch), "made in the same batch");
    // A failed run counts too: whatever the result, the read finds what is there.
    let failed = event(&json!({"type": "user", "message": {"content": [
        {"type": "tool_result", "tool_use_id": "a", "content": "error", "is_error": true},
    ]}}));
    assert!(created(&rows, &[failed]));
}

#[test]
fn other_calls_and_results_start_none() {
    let mut rows = Rows::new(PathBuf::from("/r"));
    let _ = rows.apply(call("a", "Bash", "gh pr list"));
    let _ = rows.apply(call("b", "Bash", "echo \"gh pr create\""));
    let _ = rows.apply(call("c", "Task", "gh pr create"));
    for id in ["a", "b", "c", "unknown"] {
        assert!(!created(&rows, &[result(id)]), "{id}");
    }
    // The call alone, its result not come yet.
    let fresh = Rows::new(PathBuf::from("/r"));
    assert!(!created(&fresh, &[call("d", "Bash", "gh pr create")]));
    assert!(!created(&fresh, &[]));
}
