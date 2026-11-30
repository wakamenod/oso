//! `RET` on what a native session's reply writes (ADR 0198), with a fake `claude -p` whose reply
//! names a file of the project at a line, one that is not there, and an `http` address: the
//! file opens in the next window at its line, the transcript staying in the other; the missing
//! one opens nothing; the address is copied, not opened, so no browser starts here. `RET` on a
//! line with none of them says so and opens nothing. A name two of the project's files end in
//! is offered in a prompt, and the one picked opens, then at once on the next `RET`.
//!
//! Must not depend on: the app's internals; what a line holds, and where a path is found, have
//! their own tests.

use std::fs;

use serde_json::{Value, json};

use super::super::super::spaces::trust_restricted;
use super::super::super::worktrees::keys;
use super::{Flow, MESSAGE, in_composer, text};

/// The fake: the stream the flow wrote, then the exit the flow writes to `go`.
const LINKS_FAKE: &str = r#"#!/bin/sh
dir='DIR'
IFS= read -r first
cat "$dir/stream.jsonl"
while [ ! -f "$dir/go" ]; do sleep 0.1; done
exit "$(cat "$dir/go")"
"#;

/// The reply: a file at a line, in inline code, one that is not there, and an `http` address.
const REPLY: &str =
    "Look at `src/lib.rs:3` first.\n\nNot gone/away.rs either.\n\nSee http://example.test/doc now.";

fn lines(lines: &[Value]) -> String {
    let lines: Vec<String> = lines.iter().map(Value::to_string).collect();
    format!("{}\n", lines.join("\n"))
}

/// A reply that names a file by its name alone, which two of the project's files have.
const SHORT: &str = "Edit `c.rs` next.";

/// The person's message replayed, the whole reply `reply`, and the turn's end.
fn replied_with(reply: &str) -> String {
    lines(&[
        json!({"type": "system", "subtype": "init", "cwd": "/w", "session_id": "s", "model": "m"}),
        json!({"type": "user", "isReplay": true, "message": {"content": MESSAGE}}),
        json!({"type": "assistant", "message": {"id": "m1", "content": [{"type": "text", "text": reply}]}}),
        json!({"type": "result", "subtype": "success", "duration_ms": 10}),
    ])
}

/// The person's message replayed, the whole of [`REPLY`], and the turn's end.
fn replied() -> String {
    replied_with(REPLY)
}

fn in_transcript(state: &Value) -> bool {
    state["buffer"]["name"] == "*claude: proj*"
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn ret_opens_the_file_a_reply_names_and_copies_an_http_address() {
    let flow = Flow::with("native-links", LINKS_FAKE, &replied());
    fs::create_dir_all(flow.project.join("src")).unwrap();
    fs::write(flow.project.join("src/lib.rs"), "one\ntwo\nthree\nfour\n").unwrap();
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
    app.wait_for("the reply", |state| {
        in_transcript(state) && text(state).contains("http://example.test/doc")
    });
    app.send_keys("C-x 1");

    // On the file's name: it opens in a window of its own, at line 3.
    app.send_keys("M-< C-s l i b RET");
    app.send_keys("RET");
    let state = app.wait_for("the file at its line", |state| {
        state["buffer"]["name"] == "lib.rs" && state["cursor"]["row"] == 2
    });
    assert!(text(&state).contains("three"), "{state}");
    // The transcript is still shown, in the other window.
    app.send_keys("C-x o");
    app.wait_for("back in the transcript", in_transcript);

    // A file that is not there opens nothing: point stays in the transcript, where the next
    // search finds the address, and no buffer of it is made (checked at the end).
    app.send_keys("M-< C-s a w a y RET");
    app.send_keys("RET");

    // An `http` address is copied, not opened: yanked in the composer.
    app.send_keys("M-< C-s e x a m p l e RET");
    app.send_keys("RET");
    app.send_keys("i");
    app.wait_for("the composer", in_composer);
    app.send_keys("C-y");
    app.wait_for("the address yanked", |state| {
        in_composer(state) && text(state).contains("http://example.test/doc")
    });
    app.send_keys("C-x h C-w C-c C-o");
    app.wait_for("the transcript", in_transcript);
    let state = app.state();
    let names: Vec<_> = (state["buffers"].as_array().unwrap().iter())
        .map(|buffer| buffer["name"].as_str().unwrap_or_default().to_owned())
        .collect();
    assert!(!names.iter().any(|name| name.contains("away")), "{names:?}");

    flow.scratch.write("go", b"0");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn ret_offers_the_files_a_short_name_may_be_and_remembers_the_pick() {
    let flow = Flow::with("native-links-short", LINKS_FAKE, &replied_with(SHORT));
    for (dir, text) in [("a", "aye\n"), ("b", "bee\n")] {
        fs::create_dir_all(flow.project.join(dir)).unwrap();
        fs::write(flow.project.join(dir).join("c.rs"), text).unwrap();
    }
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
    app.wait_for("the reply", |state| {
        in_transcript(state) && text(state).contains("Edit c.rs next.")
    });
    app.send_keys("C-x 1");

    // Both are offered, nearest and shortest first, then by name; the second is picked.
    app.send_keys("M-< C-s c . r s RET C-b");
    app.send_keys("RET");
    let state = app.wait_for("the prompt", |state| {
        state["prompts"][0]["prompt"] == "Open c.rs: "
    });
    let rows = &state["prompts"][0]["completion"]["rows"];
    assert_eq!(rows, &serde_json::json!(["a/c.rs", "b/c.rs"]), "{state}");
    app.send_keys("C-n RET");
    app.wait_for("the file picked", |state| {
        state["buffer"]["name"] == "c.rs" && text(state).contains("bee")
    });

    // The next `RET` opens it at once.
    app.send_keys("C-x o");
    app.wait_for("back in the transcript", in_transcript);
    app.send_keys("C-x 1 RET");
    let state = app.wait_for("the file again", |state| {
        state["buffer"]["name"] == "c.rs" && text(state).contains("bee")
    });
    assert_eq!(state["prompts"], serde_json::json!([]), "{state}");

    flow.scratch.write("go", b"0");
}
