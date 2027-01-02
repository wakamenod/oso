//! What a native session tells the person (ADR 0393): the fake's `oso mcp`, its child as Claude Code's is, calls
//! `tell_person` while the person is in another buffer and types. The header's sign and a line say it, the line is in
//! neither `*Messages*` nor the log, `C-c C-j` goes to its block, and the sign goes once that was in view. An unseen one is
//! there after a real `oso-restart`.
//!
//! Must not depend on: the app's internals, or the limits and the words, which have their own tests. Driven by the
//! control socket and the fake alone; no real key event is posted.

use std::fs;
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

use super::super::super::harness::{App, sockets};
use super::super::super::session_tools::{Bridge, Run};
use super::carried_bridge::fake;
use super::carried_streaming::{transcript_shows, under_way_with};
use super::{Flow, text};

const WORDS: &str = "The dist is ready, 14 min";

fn modeline(state: &Value) -> &str {
    state["modeline"].as_str().unwrap_or("")
}

/// Whether the header says that a session told the person something.
fn signed(state: &Value) -> bool {
    modeline(state).contains(" tells you")
}

/// Waits until the notice in view counts as seen: in front of the person alone, whose window a display with no
/// window manager gives no keyboard, and a person at the screen may take it away again.
fn seen(app: &mut App) {
    for _ in 0..60 {
        app.call("focus", Some(json!({ "focused": true })));
        if text(&app.state()).contains("Claude told you") {
            return;
        }
        thread::sleep(Duration::from_millis(500));
    }
    panic!("never seen: {}", text(&app.state()));
}

/// A session whose turn goes on, with its bridge, and the person in a file.
fn bridged(test: &str) -> (Flow, App, Bridge) {
    let (flow, mut app, pid, _) = under_way_with(test, &fake(), &[]);
    let run = flow.wait_for_file("run.1");
    let args: Vec<String> = (run.lines())
        .filter_map(|line| line.strip_prefix("arg "))
        .map(str::to_owned)
        .collect();
    // It goes with no question of Claude Code's, named whole.
    let settings = (args.iter()).find_map(|arg| arg.strip_prefix("--settings="));
    let settings: Value = serde_json::from_str(settings.expect("no --settings")).unwrap();
    let allowed = settings["permissions"]["allow"].as_array().unwrap();
    assert!(
        allowed.contains(&json!("mcp__oso__tell_person")),
        "{settings}"
    );
    let run = Run {
        pid: pid.to_string(),
        cwd: fs::canonicalize(&flow.project).unwrap(),
        args,
    };
    let mut bridge = Bridge::start_in(flow.scratch.path(), &run);
    let (listed, error) = bridge.tool_when_free("session_list", &json!({}));
    assert!(!error, "{listed}");

    app.open_file(&flow.project.join("notes.md"));
    app.wait_for("the person in a file", |state| {
        modeline(state).contains("notes.md")
    });
    (flow, app, bridge)
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn what_a_session_tells_shows_elsewhere_until_its_block_was_seen() {
    let (flow, mut app, mut bridge) = bridged("native-told");
    // Right after a key, when a call that changes something waits: this one does not.
    app.send_keys("C-n");
    let (said, error) = bridge.tool("tell_person", json!({ "text": WORDS, "outcome": "done" }));
    assert!(!error, "{said}");
    // The line is withheld from the socket, with the header beside it, until the next key.
    assert!(
        app.state().get("echo").is_none(),
        "the line shows and is withheld"
    );
    app.send_keys("C-g");
    app.wait_for("the sign after a key", signed);
    // A second one within the minute is refused, with how long to wait.
    let (said, error) = bridge.tool(
        "tell_person",
        json!({ "text": "Again", "outcome": "failed" }),
    );
    assert!(error && said.to_string().contains("one a minute"), "{said}");

    app.send_keys("C-c C-j");
    transcript_shows(&mut app, WORDS);
    transcript_shows(&mut app, "Claude tells you");
    // In view of somebody, as the key was theirs: it is seen, and quiet.
    seen(&mut app);
    app.open_file(&flow.project.join("notes.md"));
    app.wait_for("no sign", |state| {
        modeline(state).contains("notes.md") && !signed(state)
    });
    app.run_command("view-echo-area-messages", None).unwrap();
    let messages = app.wait_for("the messages", |state| {
        modeline(state).contains("*Messages*")
    });
    assert!(!messages.to_string().contains(WORDS), "kept in *Messages*");
    let log = app.stop_and_read_log();
    assert!(!log.contains(WORDS), "in the log");
}

/// An install and a restart are what follows "tell me when the dist is ready": the notice outlasts them.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_unseen_notice_is_there_after_a_restart() {
    let (_flow, mut old, mut bridge) = bridged("native-told-restart");
    let (said, error) = bridge.tool("tell_person", json!({ "text": WORDS, "outcome": "done" }));
    assert!(!error, "{said}");
    old.send_keys("C-g");
    old.wait_for("the sign", signed);
    let before = sockets();
    old.run_command("oso-restart", None)
        .expect("oso-restart runs");
    let mut new = App::started_by_a_restart(&before);
    assert!(old.wait_for_exit().success(), "the instance going exits");
    new.wait_until_ready();
    new.wait_for("the sign in the new instance", signed);
    new.send_keys("C-c C-j");
    transcript_shows(&mut new, WORDS);
    seen(&mut new);
}
