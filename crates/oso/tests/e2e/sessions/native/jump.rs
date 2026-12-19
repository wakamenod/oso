//! `M-j` beside a native session at work (ADR 0116, ADR 0165), with a fake `claude -p` whose turn
//! never ends, so that `*Spaces*` spins: the labels stay in its transcript, in a file, and in
//! `*Spaces*` itself, and a label moves point.
//!
//! Must not depend on: the app's internals; what a jump finds and when it ends have their own
//! tests in oso-core.

use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

use super::super::super::harness::App;
use super::super::super::spaces::trust_restricted;
use super::super::super::worktrees::keys;
use super::{Flow, MESSAGE, in_composer, text};

/// The fake: the stream the flow wrote, then the exit the flow writes to `go`.
const FAKE: &str = r#"#!/bin/sh
dir='DIR'
IFS= read -r first
cat "$dir/stream.jsonl"
while [ ! -f "$dir/go" ]; do sleep 0.1; done
exit "$(cat "$dir/go")"
"#;

/// The person's message replayed and a reply with a string to jump to, with no turn's end.
fn working() -> String {
    let lines = [
        json!({"type": "system", "subtype": "init", "cwd": "/w", "session_id": "s", "model": "m"}),
        json!({"type": "user", "isReplay": true, "message": {"content": MESSAGE}}),
        json!({"type": "assistant", "message": {"id": "m1", "content": [
            {"type": "text", "text": "One zq here.\n\nAnd zq there."},
        ]}}),
    ];
    let lines: Vec<String> = lines.iter().map(Value::to_string).collect();
    format!("{}\n", lines.join("\n"))
}

fn stage(state: &Value) -> &Value {
    &state["jump"]["stage"]
}

/// `M-j` and `string`: its labels show, and still do once the spinner turned many times.
fn labels_stay(app: &mut App, string: &str) -> Value {
    app.send_keys(&format!("M-j {}", keys(string)));
    app.wait_for("the labels", |state| stage(state) == "labels");
    thread::sleep(Duration::from_millis(1500));
    let state = app.state();
    assert_eq!(stage(&state), "labels", "{}", state["echo"]);
    assert_eq!(state["echo"], format!("Jump: {string}"));
    state
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn m_j_labels_stay_while_a_session_works_until_a_label_is_typed() {
    let flow = Flow::with("native-jump", FAKE, &working());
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
    app.wait_for("the reply, the session at work", |state| {
        state["buffer"]["name"] == "*claude: proj*"
            && text(state).contains("And zq there.")
            && (state["sessions"]["sessions"].as_array())
                .is_some_and(|all| all.iter().any(|session| session["state"] == "working"))
    });

    // In the transcript: a label moves point.
    let before = labels_stay(&mut app, "zq")["cursor"]["offset"].clone();
    app.send_keys("a");
    let state = app.wait_for("the jump over", |state| state["jump"].is_null());
    assert_ne!(state["cursor"]["offset"], before);
    assert_eq!(state["buffer"]["name"], "*claude: proj*");

    // In a file, and with labels in `*Spaces*`, whose spinner waits for them.
    app.send_keys("C-x b");
    app.send_keys(&keys("notes.md"));
    app.send_keys("RET");
    app.wait_for("the file", |state| state["buffer"]["name"] == "notes.md");
    labels_stay(&mut app, "no");
    app.send_keys("C-g");
    let state = labels_stay(&mut app, "pr");
    assert!(
        state["jump"]["count"].as_u64() >= Some(1),
        "{}",
        state["jump"]
    );
    app.send_keys("C-g");
    app.wait_for("the jump over", |state| state["jump"].is_null());

    flow.scratch.write("go", b"0");
}
