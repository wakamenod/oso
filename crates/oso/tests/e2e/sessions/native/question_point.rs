//! Point and a native session's questions (ADR 0182, "Point"; ADR 0310; ADR 0315), with the cards'
//! fake asking about `AskUserQuestion`s its stream shows: no questions' float opens by itself,
//! whatever the input source, and a digit typed in the composer is text there; `C-c C-j` opens it;
//! once its questions are sent, a next request that waited already keeps point on its line, and
//! its float opens on `C-c C-j` again; a tall question is one row in the conversation; and no key
//! takes an option that was scrolled out of view (ADR 0353).
//!
//! Must not depend on: the app's internals. The input source is the dev socket's, never the
//! keyboard's.

use std::thread;
use std::time::Duration;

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
    assert_eq!(slots(&state), ["request", "composer"], "{state}");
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
        question(state)["picked"] == json!([[]]) && super::questions::line_asks(state, 1)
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
        super::questions::line_asks(state, 1)
    });
    thread::sleep(LONG);
    let state = app.state();
    assert_eq!(state["buffer"]["name"], "*claude: proj*", "{state}");
    let shown = text(&state);
    assert!(shown.trim_end().ends_with("⚠ Claude asks"), "{state}");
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
        super::questions::line_asks(state, 2)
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

/// Scrolls the float to its end, whose last rows are below the mark's, and then back to its start:
/// its question was read, and its options, at the end, are out of view. A page is read once a frame
/// showed it, so each stays for a while, and is gone to again if no frame came in it.
fn scrolled_off(app: &mut App) {
    for _ in 0..5 {
        app.call("focus", Some(json!({ "focused": true })));
        for key in ["C-v", "M-v"] {
            for _ in 0..20 {
                app.send_keys(key);
                thread::sleep(Duration::from_millis(100));
                if app.state()["echo"] == "No more rows that way" {
                    break;
                }
            }
        }
        if question(&app.state())["read"] == json!([true]) {
            return;
        }
    }
    panic!("the question was not read: {}", app.state());
}

/// What the echo area says of a key that took nothing, as what it would take was out of view.
const OUT_OF_VIEW: &str = "Not taken: it was out of view";

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_key_brings_an_option_out_of_view_back_and_the_next_one_takes_it() {
    let (flow, mut app) = asking("native-question-unseen", &[tall()]);
    keyboard(&mut app, Plain);
    thread::sleep(LONG);
    asks(&flow, &mut app, "ask", Plain);
    app.wait_for("the question's line", |state| {
        super::questions::line_asks(state, 1)
    });
    app.send_keys("C-c C-j");
    app.wait_for("the float", in_float);
    // The question was read whole, so that nothing but the view keeps a pick from being sent.
    scrolled_off(&mut app);
    thread::sleep(LONG);
    app.send_keys("RET");
    let state = app.state();
    assert_eq!(state["echo"], OUT_OF_VIEW, "{state}");
    assert_eq!(question(&state)["picked"], json!([[]]), "{state}");
    assert!(in_float(&state), "{state}");
    // A digit is of the question at the mark, whose option may be out of view as well: the mark goes
    // to it.
    scrolled_off(&mut app);
    thread::sleep(LONG);
    app.send_keys("2");
    let state = app.state();
    assert_eq!(state["echo"], OUT_OF_VIEW, "{state}");
    assert_eq!(question(&state)["picked"], json!([[]]), "{state}");
    assert_eq!(question(&state)["spot"], json!([0, 1]), "{state}");
    send(&mut app, "RET");
    app.wait_for("the composer once answered", in_composer);
    // The fake gathers `answers` of two requests: this is its only one's, once its line is whole.
    let answered = loop {
        let answered = flow.wait_for_file("answered");
        if answered.ends_with('\n') {
            break answered;
        }
        thread::sleep(LONG);
    };
    let answer = super::said(answered.trim_end());
    let given = &answer["updatedInput"]["answers"];
    let given: Vec<&Value> = given.as_object().unwrap().values().collect();
    assert_eq!(given, [&json!("No")]);
    end(&flow, app);
}
