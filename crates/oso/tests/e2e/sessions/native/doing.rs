//! What a native session does, at the right edge of its row of `*Spaces*` (ADR 0306, "At the
//! right edge, as amended"), with a fake `claude -p` whose stream calls a tool and waits: the
//! row says the tool in oso's word while it runs, then the next two, an MCP server's as `tool`,
//! and none of them once the turn ended. It says so with the spinner off too, when no tick
//! draws the list.
//!
//! Must not depend on: the app's internals; the words, their hold and the row's layout have
//! their own tests.

use std::fs;

use serde_json::{Value, json};

use super::super::super::spaces::{list, trust_restricted};
use super::super::super::worktrees::keys;
use super::{Flow, MESSAGE, in_composer};

/// The fake: the stream the flow wrote, the rest of it in two parts, each once the flow says
/// so, then the exit the flow writes to `go`.
const DOING_FAKE: &str = r#"#!/bin/sh
dir='DIR'
IFS= read -r first
cat "$dir/stream.jsonl"
for part in two three; do
  while [ ! -f "$dir/$part" ]; do sleep 0.1; done
  cat "$dir/$part.jsonl"
done
while [ ! -f "$dir/go" ]; do sleep 0.1; done
exit "$(cat "$dir/go")"
"#;

fn lines(lines: &[Value]) -> String {
    let lines: Vec<String> = lines.iter().map(Value::to_string).collect();
    format!("{}\n", lines.join("\n"))
}

fn call(id: &str, name: &str) -> Value {
    json!({"type": "assistant", "message": {"id": format!("m{id}"), "content": [
        {"type": "tool_use", "id": id, "name": name, "input": {}}
    ]}})
}

fn result(id: &str) -> Value {
    json!({"type": "user", "message": {"content": [
        {"type": "tool_result", "tool_use_id": id, "content": "ok"}
    ]}})
}

/// Whether a row of `*Spaces*` ends with `said` and an age under a minute or of a few.
fn says(state: &Value, said: &str) -> bool {
    list(state)
        .lines()
        .any(|row| row.contains(&format!("  {said} · ")))
}

/// Whether a row says any of the words of the flow.
fn says_a_word(state: &Value) -> bool {
    ["Bash", "tool", "2 tools"]
        .iter()
        .any(|word| says(state, word))
}

fn a_row_says_what_runs(test: &str, setting: &str) {
    let first = lines(&[
        json!({"type": "system", "subtype": "init", "cwd": "/w", "session_id": "s", "model": "m"}),
        json!({"type": "user", "isReplay": true, "message": {"content": MESSAGE}}),
        call("t1", "Bash"),
    ]);
    let flow = Flow::with(test, DOING_FAKE, &first);
    // `[sessions]` is the configuration's last table.
    let config = fs::read_to_string(&flow.config).unwrap();
    fs::write(&flow.config, format!("{config}{setting}")).unwrap();
    let two = lines(&[
        result("t1"),
        call("t2", "mcp__server__look"),
        call("t3", "Read"),
    ]);
    let three = lines(&[
        result("t2"),
        result("t3"),
        json!({"type": "result", "subtype": "success", "duration_ms": 10}),
    ]);
    flow.scratch.write("two.jsonl", two.as_bytes());
    flow.scratch.write("three.jsonl", three.as_bytes());
    let mut app = flow.start();
    app.open_file(&flow.project.join("notes.md"));
    trust_restricted(&mut app, "proj");
    app.wait_for("the project trusted", |state| {
        state["modeline"]
            .as_str()
            .is_some_and(|modeline| !modeline.contains("restricted"))
    });
    app.run_command("claude", None).unwrap();
    app.wait_for("the composer", in_composer);
    app.send_keys(&keys(MESSAGE));
    app.send_keys("C-c C-c");

    app.wait_for("the call said", |state| says(state, "Bash"));
    flow.scratch.write("two", b"");
    let both = app.wait_for("two calls under two words", |state| says(state, "2 tools"));
    assert!(!list(&both).contains("server"), "{}", list(&both));
    flow.scratch.write("three", b"");
    // `done` becomes `to review` once git finds changes: a read may come too late to see it.
    app.wait_for("no word of what ran, the turn ended", |state| {
        !says_a_word(state) && list(state).contains(['●', '◆', '○'])
    });

    flow.scratch.write("go", b"0");
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_native_sessions_row_says_what_it_does() {
    a_row_says_what_runs("native-doing", "");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_native_sessions_row_says_what_it_does_with_the_spinner_off() {
    a_row_says_what_runs("native-doing-still", "spinner = false\n");
}
