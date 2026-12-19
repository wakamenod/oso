//! Point and a native session's questions (ADR 0182, "Point"; ADR 0310; ADR 0315), with the cards'
//! fake asking about `AskUserQuestion`s its stream shows: no questions' float opens by itself,
//! whatever the input source, and a digit typed in the composer is text there; `C-c C-j` opens it;
//! once its questions are sent, a next request that waited already keeps point on its line, and
//! its float opens on `C-c C-j` again; and a tall question is one row in the conversation.
//!
//! Must not depend on: the app's internals. The input source is the dev socket's, never the
//! keyboard's.

use std::thread;

use serde_json::{Value, json};

use super::super::super::harness::App;
use super::super::super::worktrees::keys;
use super::cards::{CARDS_FAKE, ask, questions};
use super::point::{LONG, end, slots, source, stays};
use super::questions::{in_float, name, pick, question, read_all, send};
use super::request::Keyboard::{Japanese, Plain};
use super::request::{answers, asks, keyboard};
use super::{Flow, MESSAGE, in_composer, sent, text};

/// A question of 80 lines, taller than the flows' window.
fn tall() -> Value {
    let lines: Vec<String> = (0..80)
        .map(|n| format!("line {n} of the question"))
        .collect();
    json!({"questions": [{
        "question": lines.join("\n"),
        "header": "Tall",
        "options": [{"label": "Yes"}, {"label": "No"}],
    }]})
}

/// A flow whose fake asks the first of `asked` once the flow writes `ask` and the rest once it
/// writes `ask2`, each an `AskUserQuestion`'s input.
fn asking(name: &str, asked: &[Value]) -> (Flow, App) {
    let calls: Vec<Value> = (asked.iter().enumerate())
        .map(|(at, input)| {
            json!({"type": "tool_use", "id": format!("q{}", at + 1), "name": "AskUserQuestion", "input": input})
        })
        .collect();
    let lines = [
        json!({"type": "system", "subtype": "init", "cwd": "/w", "session_id": "s", "model": "m"}),
        json!({"type": "user", "isReplay": true, "message": {"content": MESSAGE}}),
        json!({"type": "assistant", "message": {"id": "m1", "content": calls}}),
    ];
    let stream: Vec<String> = lines.iter().map(Value::to_string).collect();
    let flow = Flow::with(name, CARDS_FAKE, &format!("{}\n", stream.join("\n")));
    let asks: Vec<String> = (asked.iter().enumerate())
        .map(|(at, input)| {
            let id = format!("q{}", at + 1);
            ask(at as u64 + 2, "AskUserQuestion", &id, input)
        })
        .collect();
    flow.scratch
        .write("asks.jsonl", format!("{}\n", asks.join("\n")).as_bytes());
    let mut app = sent(&flow);
    app.wait_for("the calls", |state| {
        state["buffer"]["name"] == "*claude: proj*" && text(state).contains("AskUserQuestion")
    });
    (flow, app)
}

/// The session's flow, point in its empty composer, oso's window in front for a while.
fn in_empty_composer(name: &str, asked: &[Value]) -> (Flow, App) {
    let (flow, mut app) = asking(name, asked);
    keyboard(&mut app, Plain);
    app.send_keys("i");
    app.wait_for("the composer", in_composer);
    thread::sleep(LONG);
    (flow, app)
}

/// The first request's two questions, in their float: the first's first option taken, the second's
/// first toggled, and both sent.
fn answer_both(app: &mut App) {
    read_all(app, 2);
    pick(app, "RET");
    app.send_keys("M-n");
    app.wait_for("the second question", |state| {
        question(state)["spot"] == json!([1, 0])
    });
    pick(app, "SPC");
    app.wait_for("both answered", |state| {
        question(state)["picked"] == json!([[0], [0]])
    });
    send(app, "C-c C-c");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn no_float_opens_by_itself_and_point_goes_to_the_next_requests_line() {
    let (flow, mut app) = in_empty_composer("native-question-point", &[questions(), name()]);
    // Both requests at once: the second waits behind the first.
    asks(&flow, &mut app, "ask", Plain);
    flow.scratch.write("ask2", b"");
    stays(&mut app, "a plain source", "");
    let state = app.state();
    assert_eq!(slots(&state), ["card", "composer"], "{state}");
    assert_eq!(question(&state)["float"], false, "{state}");
    // A source told of meanwhile moves nothing; a digit in the composer is text, and picks nothing.
    source(&mut app, Japanese);
    source(&mut app, Plain);
    app.send_keys("2");
    stays(&mut app, "the digit kept", "2");
    assert_eq!(question(&app.state())["float"], false);
    assert_eq!(question(&app.state())["picked"], json!([[], []]));
    app.send_keys("DEL");
    stays(&mut app, "the digit gone", "");

    // There by their own doing, point stays for the next request, which waited already: on its
    // line, from which `C-c C-j` opens its float. Its one single-choice question sends as it is
    // taken.
    app.send_keys("C-c C-j");
    app.wait_for("the float", in_float);
    answer_both(&mut app);
    let state = app.wait_for("the next request", |state| {
        question(state)["picked"] == json!([[]])
            && (question(state)["line"].as_str()).is_some_and(|line| line.contains("Claude asks"))
    });
    assert_eq!(
        state["buffer"]["name"], "*request: proj*",
        "point stays for the next request, on its line: {state}"
    );
    assert_eq!(question(&state)["float"], false, "{state}");
    app.send_keys("C-c C-j");
    app.wait_for("the next float", in_float);
    send(&mut app, "RET");
    app.wait_for("the composer once answered", in_composer);
    assert_eq!(answers(&flow).len(), 2);
    end(&flow, app);
}

/// `key`, which declines, once the float takes a send, read or not; again while the echo area says
/// to wait.
fn send_unread(app: &mut App, key: &str) {
    for _ in 0..3 {
        super::request::until(app, "the float to take a decline", |state| {
            in_float(state) && question(state)["refusal"].is_null()
        });
        app.send_keys(key);
        if app.state()["echo"] != "Wait a moment, then answer the request" {
            return;
        }
    }
    panic!("the float took no {key}: {}", app.state());
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_question_taller_than_its_window_is_one_row_until_its_float_opens() {
    let (flow, mut app) = asking("native-question-head", &[tall()]);
    keyboard(&mut app, Plain);
    thread::sleep(LONG);
    asks(&flow, &mut app, "ask", Plain);
    // From the transcript's end, point stays, and one row there says how to answer.
    app.wait_for("the question's line", |state| {
        (question(state)["line"].as_str()).is_some_and(|line| line.contains("Claude asks"))
    });
    thread::sleep(LONG);
    let state = app.state();
    assert_eq!(state["buffer"]["name"], "*claude: proj*", "{state}");
    let shown = text(&state);
    assert!(
        shown
            .trim_end()
            .ends_with("⚠ Claude asks · C-c C-j opens it"),
        "{state}"
    );
    assert!(!shown.contains("line 79 of"), "{state}");
    // Its float, shorter than its rows, is declined unread: a decline needs no reading.
    app.send_keys("C-c C-j");
    app.wait_for("the float", in_float);
    send_unread(&mut app, "C-c C-k");
    app.wait_for("the composer once declined", in_composer);
    app.send_keys("C-c C-o");
    let state = app.wait_for("the transcript", |state| {
        state["buffer"]["name"] == "*claude: proj*"
    });
    assert!(!text(&state).contains("Claude asks"), "{state}");
    end(&flow, app);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_question_takes_no_drafts_place_by_itself_and_one_that_went_leaves_point_in_the_composer() {
    let (flow, mut app) = in_empty_composer("native-question-draft", &[questions(), name()]);
    app.send_keys(&keys("a draft"));
    app.wait_for("the draft", |state| text(state) == "a draft");
    app.send_keys("C-c C-o");
    app.wait_for("the transcript", |state| {
        state["buffer"]["name"] == "*claude: proj*"
    });
    thread::sleep(LONG);
    // From the transcript's end, a question would hide the draft: point stays.
    asks(&flow, &mut app, "ask", Plain);
    flow.scratch.write("ask2", b"");
    app.wait_for("the question's line", |state| {
        (question(state)["line"].as_str()).is_some_and(|line| line.contains("2 questions"))
    });
    thread::sleep(LONG);
    keyboard(&mut app, Plain);
    thread::sleep(LONG);
    let state = app.state();
    assert_eq!(state["buffer"]["name"], "*claude: proj*", "{state}");
    assert_eq!(question(&state)["float"], false, "{state}");
    // Opened, then withdrawn by the CLI while the next waits: the float closes, point goes to the
    // composer, with the draft, and the next request is as any other, which a draft holds back.
    app.send_keys("C-c C-j");
    app.wait_for("the float", in_float);
    flow.scratch.write("cancel", b"req-2");
    app.wait_for("the next request", |state| {
        question(state)["picked"] == json!([[]])
    });
    stays(&mut app, "the request gone", "a draft");
    assert_eq!(question(&app.state())["float"], false);
    end(&flow, app);
}
