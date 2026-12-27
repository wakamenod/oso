//! The person's message in a session on opencode, which repeats none (ADR 0341): it is taken once its turn
//! reacts, and says so if it never was. With the fake ACP agent and its plugin in their place.
//!
//! Must not depend on: the app's internals. That a real opencode repeats no live message was measured, and no
//! flow shows it.

use serde_json::{Value, json};

use super::super::super::harness::App;
use super::super::super::worktrees::keys;
use super::opencode::{script, send_long, started_with, update};
use super::{Flow, MESSAGE, in_composer, text};

fn says(kind: &str, id: &str, text: &str) -> Value {
    let kind = format!("{kind}_message_chunk");
    let content = json!({ "type": "text", "text": text });
    update(&json!({ "sessionUpdate": kind, "messageId": id, "content": content }))
}

/// [`script`], but for its turns after the first, which are `turns`, and a load that sends the first again.
fn with_turns(turns: &[Value]) -> Value {
    let mut script = script();
    let rules = script["rules"].as_array_mut().unwrap();
    rules.retain(|rule| rule["method"] != "session/prompt" || !rule["nth"].is_null());
    let later = (turns.iter().zip(2..))
        .map(|(turn, nth)| json!({ "method": "session/prompt", "nth": nth, "do": turn }));
    rules.extend(later);
    rules.push(json!({ "method": "session/load", "do": [
        says("user", "u1", MESSAGE), says("agent", "m1", "There is one file."), { "reply": {} },
    ] }));
    script
}

/// The transcript's text on one line, however it wraps.
fn line(state: &Value) -> String {
    text(state).split_whitespace().collect::<Vec<_>>().join(" ")
}

fn shows(app: &mut App, words: &str) -> String {
    line(&app.wait_for(words, |state| line(state).contains(words)))
}

/// A session whose first message was answered.
fn answered(test: &str, turns: &[Value]) -> (Flow, App) {
    let (flow, mut app) = started_with(test, &with_turns(turns));
    flow.scratch.write("plug", b"");
    shows(&mut app, "There is one file.");
    (flow, app)
}

fn exit(mut app: App) {
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

/// Answered, it stands once above its reply; refused with an error, it says that it was not taken; and one
/// whose process ends after it reacted is not put back. A load in the next oso shows the first once.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_message_is_taken_once_its_turn_reacts() {
    let error = json!([{ "error": { "code": -32603, "message": "broken" } }]);
    let ends = json!([says("agent", "m3", "I begin."), { "exit": 3 }]);
    let (flow, mut app) = answered("opencode-taken", &[error, ends]);
    let sent = format!("〉{MESSAGE}");
    let shown = shows(&mut app, &sent);
    assert!(
        shown.find(&sent) < shown.find("There is one file."),
        "{shown}"
    );
    assert_eq!(shown.matches(MESSAGE).count(), 1, "{shown}");
    assert!(!shown.contains('✗'), "{shown}");

    send_long(&mut app, &flow, "second");
    app.send_keys("C-c C-o");
    let shown = shows(&mut app, "opencode did not say it took this");
    assert!(shown.contains("✗ second"), "{shown}");

    send_long(&mut app, &flow, "third");
    app.send_keys("C-c C-o");
    let shown = shows(&mut app, "opencode exited with status 3");
    assert!(shown.contains("〉third I begin."), "{shown}");
    app.send_keys("i");
    let state = app.wait_for("the composer", in_composer);
    assert_eq!(text(&state).trim(), "", "{state}");
    exit(app);

    let mut app = flow.start();
    app.open_file(&flow.project.join("notes.md"));
    app.send_keys(&format!("C-x b {} RET", keys("*opencode: proj*")));
    shows(&mut app, "which session-resume shows and goes on with");
    app.run_command("session-resume", None).unwrap();
    app.send_keys("C-c C-o");
    let shown = shows(&mut app, "Resumed.");
    assert_eq!(shown.matches(&sent).count(), 1, "{shown}");
    exit(app);
}

/// The process ends before the turn said anything: the text is in the composer again.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_message_goes_back_when_opencode_ends_before_it_reacts() {
    let (flow, mut app) = answered("opencode-back", &[json!([{ "exit": 3 }])]);
    send_long(&mut app, &flow, "second");
    app.send_keys("C-c C-o");
    let shown = shows(&mut app, "back in the composer: second");
    assert!(!shown.contains("〉second"), "{shown}");
    app.send_keys("i");
    app.wait_for("the text in the composer", |state| {
        in_composer(state) && text(state).trim() == "second"
    });
    exit(app);
}
