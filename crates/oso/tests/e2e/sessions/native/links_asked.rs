//! A request to change a file through a link says where the link leads (ADR 0182, "Where a path leads"), on Claude
//! Code and on opencode, with their fakes; one with no link says nothing.
//!
//! Must not depend on: the app's internals; how a link is followed, and each text, have their own tests.

use std::os::unix::fs::symlink;

use serde_json::{Value, json};

use super::super::super::harness::App;
use super::cards::{CARDS_FAKE, ask};
use super::opencode_requests::{asks, chose, ends, exit, turns_after};
use super::request::{Keyboard, allow, answers, go, request};
use super::{Flow, MESSAGE, in_composer, sent, text};

/// Makes `plan.md` of `flow`'s project a link to a file beside the project, and gives the row it has.
fn linked(flow: &Flow) -> String {
    let out = flow.scratch.write("out.md", b"old\n");
    symlink(&out, flow.project.join("plan.md")).unwrap();
    let out = std::fs::canonicalize(out).unwrap();
    format!("A link: it leads to {}, outside the project", out.display())
}

/// The block's text, however the window wraps it.
fn block(app: &mut App) -> String {
    let state = app.wait_for("the request drawn", |state| {
        text(state).contains("to change a file")
    });
    let shown = text(&state);
    let at = shown.rfind("⚠ ").unwrap();
    shown[at..].split_whitespace().collect()
}

/// Goes from the composer, where point is once a request is answered, to the transcript.
fn transcript(app: &mut App) {
    app.wait_for("the composer", in_composer);
    app.send_keys("C-c C-o");
    app.wait_for("the plain file's block", |state| {
        let shown = text(state);
        shown
            .rfind("⚠ ")
            .is_some_and(|at| shown[at..].contains("notes.md"))
    });
}

fn has(block: &str, row: &str) -> bool {
    let row: String = row.split_whitespace().collect();
    block.contains(&row)
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_edit_through_a_link_says_where_it_leads_on_claude_code() {
    let edit = |file: &str| json!({ "file_path": file, "old_string": "old", "new_string": "new" });
    let lines = [
        json!({"type": "system", "subtype": "init", "cwd": "/w", "session_id": "s", "model": "m"}),
        json!({"type": "user", "isReplay": true, "message": {"content": MESSAGE}}),
        json!({"type": "assistant", "message": {"id": "m1", "content": [
            {"type": "tool_use", "id": "e1", "name": "Edit", "input": edit("plan.md")},
            {"type": "tool_use", "id": "e2", "name": "Edit", "input": edit("notes.md")},
        ]}}),
    ];
    let stream: Vec<String> = lines.iter().map(Value::to_string).collect();
    let stream = format!("{}\n", stream.join("\n"));
    let flow = Flow::with("link-asked", CARDS_FAKE, &stream);
    let row = linked(&flow);
    let asked = [
        ask(2, "Edit", "e1", &edit("plan.md")),
        ask(3, "Edit", "e2", &edit("notes.md")),
    ];
    let asked = format!("{}\n", asked.join("\n"));
    flow.scratch.write("asks.jsonl", asked.as_bytes());
    let mut app = sent(&flow);
    super::request::asks(&flow, &mut app, "ask", Keyboard::Plain);
    request(&mut app, "the edit through the link");
    let shown = block(&mut app);
    assert!(has(&shown, &row), "{row}: {shown}");
    go(&mut app);
    allow(&mut app);
    app.wait_for("the first request gone", |state| state["request"].is_null());

    super::request::asks(&flow, &mut app, "ask2", Keyboard::Plain);
    request(&mut app, "the edit of a plain file");
    transcript(&mut app);
    let shown = block(&mut app);
    assert!(
        has(&shown, "notes.md") && !has(&shown, "it leads to"),
        "{shown}"
    );
    go(&mut app);
    allow(&mut app);
    // The fake tells both once it has both.
    let said = answers(&flow);
    assert!(
        said.len() == 2 && said.iter().all(|said| said["behavior"] == "allow"),
        "{said:?}"
    );
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_edit_through_a_link_says_where_it_leads_on_opencode() {
    let edit = |file: &str| {
        json!({ "name": "edit", "kind": "edit", "title": file,
            "rawInput": { "path": file, "oldString": "old", "newString": "new" } })
    };
    let end = json!([{ "answer": chose("once"), "do": [ends("end_turn")] }]);
    let plain = json!([{ "answer": chose("once"), "do": [asks("c2", &edit("notes.md"), &end)] }]);
    let mut row = String::new();
    let (_flow, mut app) = turns_after(
        "opencode-link-asked",
        &[json!([asks("c1", &edit("plan.md"), &plain)])],
        |flow| row = linked(flow),
    );
    request(&mut app, "the edit through the link");
    let shown = block(&mut app);
    assert!(has(&shown, &row), "{row}: {shown}");
    go(&mut app);
    allow(&mut app);
    app.wait_for("the edit of a plain file", |state| {
        in_composer(state) && !state["request"].is_null()
    });
    transcript(&mut app);
    let shown = block(&mut app);
    assert!(
        has(&shown, "notes.md") && !has(&shown, "it leads to"),
        "{shown}"
    );
    exit(app);
}
