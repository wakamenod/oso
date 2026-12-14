//! Point and a native session's question (ADR 0182, "Point", "Questions"; ADR 0315), with the cards'
//! fake asking about `AskUserQuestion`s its stream shows: point goes to no answer input by itself,
//! whatever the input source, and a digit typed in the composer is text there; `C-c C-j` goes to
//! it; a call's next question, and a next request that waited already, keep point in the answer
//! input; and a tall question shows its head.
//!
//! Must not depend on: the app's internals. The input source is the dev socket's, never the
//! keyboard's.

use std::thread;

use serde_json::{Value, json};

use super::super::super::harness::App;
use super::super::super::worktrees::keys;
use super::cards::{CARDS_FAKE, ask, questions};
use super::point::{LONG, end, slots, source, stays};
use super::questions::{in_answer, name, question, read_whole, take};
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

/// The first request's two questions, from the answer input: the first taken, after which point is
/// in the input still, at the second; the second's first option marked and given.
fn answer_both(app: &mut App) {
    read_whole(app, [1, 2], 2);
    take(app, "RET");
    let state = app.wait_for("the second question", |state| {
        question(state)["place"] == json!([2, 2])
    });
    assert!(in_answer(&state), "the next question keeps point: {state}");
    read_whole(app, [2, 2], 3);
    take(app, "TAB");
    take(app, "RET");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn point_stays_whatever_the_source_and_stays_in_the_answer_input_for_the_next() {
    let (flow, mut app) = in_empty_composer("native-question-point", &[questions(), name()]);
    // Both requests at once: the second waits behind the first.
    asks(&flow, &mut app, "ask", Plain);
    flow.scratch.write("ask2", b"");
    stays(&mut app, "a plain source", "");
    let state = app.state();
    assert_eq!(slots(&state), ["card", "composer"], "{state}");
    assert_eq!(question(&state)["answering"], false, "{state}");
    // A source told of meanwhile moves nothing; a digit in the composer is text, and picks nothing.
    source(&mut app, Japanese);
    source(&mut app, Plain);
    app.send_keys("2");
    stays(&mut app, "the digit kept", "2");
    assert_eq!(question(&app.state())["answering"], false);
    app.send_keys("DEL");
    stays(&mut app, "the digit gone", "");

    // There by their own doing, point stays, from one question to the next and to the next
    // request, which waited already.
    app.send_keys("C-c C-j");
    app.wait_for("the answer input", in_answer);
    answer_both(&mut app);
    let state = app.wait_for("the next request", |state| {
        question(state)["place"] == json!([1, 1])
            && (question(state)["line"].as_str()).is_some_and(|line| line.contains("Claude asks"))
    });
    assert!(
        in_answer(&state),
        "point stays for the next request: {state}"
    );
    read_whole(&mut app, [1, 1], 2);
    take(&mut app, "RET");
    app.wait_for("the composer once answered", in_composer);
    assert_eq!(answers(&flow).len(), 2);
    end(&flow, app);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_question_taller_than_its_window_shows_its_head() {
    let (flow, mut app) = asking("native-question-head", &[tall()]);
    keyboard(&mut app, Plain);
    thread::sleep(LONG);
    asks(&flow, &mut app, "ask", Plain);
    // From the transcript's end, where the window follows, point stays, and its head shows there.
    app.wait_for("the question's line", |state| {
        (question(state)["line"].as_str()).is_some_and(|line| line.contains("Claude asks"))
    });
    thread::sleep(LONG);
    let state = app.state();
    assert_eq!(state["buffer"]["name"], "*claude: proj*", "{state}");
    assert!(text(&state).starts_with("⚠ Claude asks"), "{state}");
    assert!(!text(&state).contains("line 79 of"), "{state}");
    app.send_keys("C-c C-j");
    app.wait_for("the answer input", in_answer);
    take(&mut app, "C-c C-k");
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
        (question(state)["line"].as_str()).is_some_and(|line| line.contains("Claude asks 1/2"))
    });
    thread::sleep(LONG);
    keyboard(&mut app, Plain);
    thread::sleep(LONG);
    let state = app.state();
    assert_eq!(state["buffer"]["name"], "*claude: proj*", "{state}");
    assert_eq!(question(&state)["answering"], false, "{state}");
    // Gone to, then withdrawn by the CLI while the next waits: point goes to the composer, with
    // the draft, and the next request is as any other, which a draft holds back.
    app.send_keys("C-c C-j");
    app.wait_for("the answer input", in_answer);
    flow.scratch.write("cancel", b"req-2");
    app.wait_for("the next request", |state| {
        question(state)["place"] == json!([1, 1])
    });
    stays(&mut app, "the request gone", "a draft");
    assert_eq!(question(&app.state())["answering"], false);
    end(&flow, app);
}
