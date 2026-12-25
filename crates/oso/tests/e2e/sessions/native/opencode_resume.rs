//! A stopped session on opencode that resumes (ADR 0341, step 7.1), with the fake ACP agent and its
//! plugin in their place.
//!
//! Must not depend on: the app's internals. What a real opencode does after a cut was measured, and no flow
//! shows it.

use std::path::Path;

use serde_json::{Value, json};

use super::super::super::harness::App;
use super::super::super::worktrees::keys;
use super::opencode::{CONVERSATION, read, script, send_long, started_with};
use super::opencode_turns::{CHILD, says};
use super::{Flow, text, tracked};

/// [`script`], but for an agent whose process ends in its second turn, and that answers `session/resume`
/// with `answer`.
fn cut_off(answer: &Value) -> Value {
    let mut script = script();
    let rules = script["rules"].as_array_mut().unwrap();
    let second = (rules.iter_mut())
        .find(|rule| rule["method"] == "session/prompt" && rule["nth"].is_null())
        .unwrap();
    second["do"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "exit": 3 }));
    rules.push(json!({ "method": "session/resume", "do": [answer] }));
    script
}

/// A session whose process ended in its second turn, with a subagent at work.
fn ended_at_work(test: &str, answer: &Value) -> (Flow, App) {
    let (flow, mut app) = started_with(test, &cut_off(answer));
    flow.scratch.write("plug", b"");
    app.wait_for("the reply", |state| {
        text(state).contains("There is one file.")
    });
    says(&flow, 1, CHILD, "started");
    app.wait_for("the subagent's work", |state| tracked(state) == "working");
    send_long(&mut app, &flow, "take long");
    app.send_keys("C-c C-o");
    app.wait_for("the session ended", |state| {
        (state["modeline"].as_str()).is_some_and(|line| line.contains("failed"))
    });
    // The next process has a plugin that says nothing more.
    std::fs::remove_file(flow.scratch.path().join("say-1")).unwrap();
    (flow, app)
}

/// The transcript's text on one line, however it wraps.
fn line(state: &Value) -> String {
    text(state).split_whitespace().collect::<Vec<_>>().join(" ")
}

fn exit(mut app: App) {
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

/// The conversation is opened again, its rows kept, what was cut off said, and nothing sent until the
/// person writes; then the next oso resumes it too.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_session_cut_off_resumes_and_sends_nothing_until_the_person_writes() {
    let (flow, mut app) = ended_at_work("opencode-resume", &json!({ "reply": {} }));
    app.run_command("session-resume", None).unwrap();
    app.wait_for("the resume", |_| !read(&flow, "session/resume").is_empty());
    app.send_keys("C-c C-o");
    let state = app.wait_for("what was cut off", |state| {
        line(state).contains("The last turn was cut off: nothing goes on until you write.")
    });
    assert!(
        line(&state)
            .contains("Subagents that were at work are gone, and the agent does not know it."),
        "{state}"
    );
    assert!(text(&state).contains("There is one file."), "{state}");
    let asked = &read(&flow, "session/resume")[0]["params"];
    assert_eq!(asked["sessionId"], CONVERSATION);
    let directory = asked["cwd"].as_str().unwrap();
    assert_eq!(
        Path::new(directory).canonicalize().unwrap(),
        flow.project.canonicalize().unwrap()
    );
    std::thread::sleep(std::time::Duration::from_secs(1));
    assert_eq!(read(&flow, "session/new"), Vec::<Value>::new());
    assert_eq!(read(&flow, "session/prompt"), Vec::<Value>::new());

    send_long(&mut app, &flow, "go on");
    app.send_keys("C-c C-o");
    app.wait_for("the reply after the resume", |state| {
        text(state).matches("There is one file.").count() == 2
    });
    exit(app);

    // In a new oso its rows are not there, which is said.
    let mut app = flow.start();
    app.open_file(&flow.project.join("notes.md"));
    app.send_keys(&format!("C-x b {} RET", keys("*claude: proj*")));
    app.wait_for("the session, stopped", |state| {
        line(state).contains("which session-resume goes on with")
    });
    app.run_command("session-resume", None).unwrap();
    // Each process starts the file of what it read anew: not the one before's, whose prompts are there.
    app.wait_for("its own process, given no message", |_| {
        !read(&flow, "session/resume").is_empty() && read(&flow, "session/prompt").is_empty()
    });
    app.send_keys("C-c C-o");
    let state = app.wait_for("the resume in a new oso", |state| {
        line(state).contains("Resumed. Its earlier turns are not shown yet.")
    });
    assert!(!line(&state).contains("cut off"), "{state}");
    send_long(&mut app, &flow, "and on");
    app.send_keys("C-c C-o");
    app.wait_for("its reply", |state| {
        text(state).contains("There is one file.")
    });
    exit(app);
}

/// opencode refuses a conversation that moved: the session stays stopped, and says where it works.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_session_that_moved_does_not_resume_and_says_where_it_works() {
    let moved = json!({ "error": { "code": -32602, "message": "it does not belong to cwd", "data": {
        "sessionId": CONVERSATION, "cwd": "/a", "directory": "/w/other" } } });
    let (flow, mut app) = ended_at_work("opencode-moved", &moved);
    app.run_command("session-resume", None).unwrap();
    app.send_keys("C-c C-o");
    app.wait_for("where it works", |state| {
        line(state).contains(
            "it works in /w/other now, and oso resumes it only in the directory it started in",
        )
    });
    assert_eq!(read(&flow, "session/new"), Vec::<Value>::new());
    assert_eq!(read(&flow, "session/prompt"), Vec::<Value>::new());
    exit(app);
}
