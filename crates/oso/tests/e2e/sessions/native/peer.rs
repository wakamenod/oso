//! A message from another session in a native transcript (ADR 0200, "A message from another
//! session, as amended"), with a fake `claude -p` that replays it as CLI 2.1.332 does, synthetic
//! and wrapped, after the person's turn: it is one folded line that starts its own turn, whose
//! call folds under it; neither the wrapper nor the CLI's warning shows; `p` stops at it and
//! `TAB` there opens its words.
//!
//! Must not depend on: the app's internals; which lines make one, the split of a turn and the
//! row's look have their own tests.

use serde_json::{Value, json};

use super::super::super::spaces::trust_restricted;
use super::super::super::worktrees::keys;
use super::{Flow, MESSAGE, in_composer, text, untimed};

/// The fake: the stream the flow wrote, then the exit the flow writes to `go`.
const PEER_FAKE: &str = r#"#!/bin/sh
dir='DIR'
IFS= read -r first
cat "$dir/stream.jsonl"
while [ ! -f "$dir/go" ]; do sleep 0.1; done
exit "$(cat "$dir/go")"
"#;

/// What the other session wrote.
const BODY: &str = "Please look at it. Then tell me.";

fn lines(lines: &[Value]) -> String {
    let lines: Vec<String> = lines.iter().map(Value::to_string).collect();
    format!("{}\n", lines.join("\n"))
}

/// The person's turn, then one another session's message started, with a call.
fn stream() -> String {
    let wrapped = format!(
        "Another Claude session sent a message:\n<cross-session-message from=\"uds:/s\" \
         from-name=\"probe\" from-mode=\"prompting\">\n{BODY}\n</cross-session-message>\n\n\
         This came from another Claude session — not typed by your user."
    );
    lines(&[
        json!({"type": "system", "subtype": "init", "cwd": "/w", "session_id": "s", "model": "m"}),
        json!({"type": "user", "isReplay": true, "message": {"content": MESSAGE}}),
        json!({"type": "assistant", "message": {"id": "m1", "content": [{"type": "text", "text": "First."}]}}),
        json!({"type": "result", "subtype": "success", "duration_ms": 10}),
        json!({"type": "user", "isReplay": true, "isSynthetic": true, "parent_tool_use_id": null,
            "message": {"role": "user", "content": wrapped},
            "origin": {"kind": "peer", "name": "probe", "body": BODY}}),
        json!({"type": "assistant", "message": {"id": "m2", "content": [
            {"type": "tool_use", "id": "t1", "name": "Bash", "input": {"command": "ls"}}]}}),
        json!({"type": "user", "message": {"content": [
            {"type": "tool_result", "tool_use_id": "t1", "content": "ok"}]}}),
        json!({"type": "assistant", "message": {"id": "m3", "content": [{"type": "text", "text": "Looked."}]}}),
        json!({"type": "result", "subtype": "success", "duration_ms": 4200}),
    ])
}

fn in_transcript(state: &Value) -> bool {
    state["buffer"]["name"] == "*claude: proj*"
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_message_from_another_session_is_one_line_that_starts_its_turn() {
    let flow = Flow::with("native-peer", PEER_FAKE, &stream());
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
    app.send_keys("C-c C-o");
    // Its result folds the turn.
    let state = app.wait_for("the second turn's end", |state| {
        in_transcript(state) && text(state).contains("▸ Worked 4.2 s")
    });
    let shown = untimed(&text(&state));
    assert!(
        shown.contains("▸ Message from probe · Please look at it.…\n\n▸ Worked 4.2 s · 1 tool (Bash 1)\n\n  Looked."),
        "{shown}"
    );
    assert!(!shown.contains("cross-session"), "{shown}");
    assert!(!shown.contains("This came from"), "{shown}");
    // The person's turn is its own, before it.
    assert!(shown.contains("First."), "{shown}");

    // `p` from the end stops at it, and `TAB` there opens its words, then folds them again.
    app.send_keys("C-x 1 M-> p");
    app.wait_for("point on the message", |state| {
        let row = state["cursor"]["row"].as_u64().unwrap_or(u64::MAX);
        let row = usize::try_from(row).unwrap_or(usize::MAX);
        let shown = text(state);
        let line = shown.lines().nth(row).unwrap_or_default();
        line.starts_with("▸ Message from probe")
    });
    app.send_keys("TAB");
    app.wait_for("its words open", |state| {
        text(state).contains("▾ Message from probe\n  Please look at it. Then tell me.")
    });
    app.send_keys("TAB");
    app.wait_for("its words folded", |state| {
        text(state).contains("▸ Message from probe · Please look at it.…")
    });

    flow.scratch.write("go", b"0");
}
