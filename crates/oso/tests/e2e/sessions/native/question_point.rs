//! Point and a native session's question (ADR 0182, "Point", "Questions"), with the cards' fake
//! asking about `AskUserQuestion`s its stream shows: point goes by itself to the answer input from
//! the empty composer, whose place it takes; what is typed as it goes is a draft there, and from
//! the transcript nothing; not with a Japanese input source; a call's next question, and a next
//! request that waited already, keep point in the answer input, whatever the source; a press on the
//! input as it came is the composer's; and a tall question shows its head.
//!
//! Must not depend on: the app's internals. The input source is the dev socket's, never the
//! keyboard's. Text typed "as point comes" is typed with oso's window not in front, where nothing
//! takes a key whatever the time, so that no flow races half a second.

use std::thread;

use serde_json::{Value, json};

use super::super::super::harness::App;
use super::super::super::worktrees::keys;
use super::cards::{CARDS_FAKE, ask, questions};
use super::point::{LONG, end, front, slots, source, stays};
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

/// Waits until point went to the answer input by itself, as a plain input source has it.
fn comes(app: &mut App, what: &str) -> Value {
    let mut state = Value::Null;
    for _ in 0..80 {
        keyboard(app, Plain);
        thread::sleep(std::time::Duration::from_millis(250));
        state = app.state();
        if in_answer(&state) {
            return state;
        }
    }
    panic!(
        "no {what}: focused {}, request {}, buffer {}",
        state["sessions"]["focused"], state["request"], state["buffer"]["name"]
    );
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
fn point_goes_to_a_questions_answer_input_and_a_letter_typed_as_it_goes_is_a_draft() {
    let (flow, mut app) = in_empty_composer("native-question-point", &[questions(), name()]);
    asks(&flow, &mut app, "ask", Plain);
    let state = comes(&mut app, "point in the answer input");
    assert_eq!(slots(&state), ["card", "composer"], "{state}");
    assert_eq!(question(&state)["answering"], true, "{state}");

    // Typed as it goes: the composer is back, with it, and nothing is answered.
    front(&mut app, false);
    app.send_keys("y");
    let state = app.wait_for("the draft", in_composer);
    assert_eq!(text(&state), "y", "{state}");
    assert_eq!(question(&state)["answering"], false, "{state}");
    app.send_keys(&keys("es please"));
    front(&mut app, true);
    stays(&mut app, "the draft kept", "yes please");
    // Cleared, half a second with no key and point goes again.
    app.send_keys("C-a C-k");
    comes(&mut app, "point in the answer input again");

    // RET as it goes does nothing.
    front(&mut app, false);
    app.send_keys("RET");
    let state = app.state();
    assert!(in_answer(&state), "{state}");
    assert_eq!(state["echo"], "Wait a moment, then answer the request");
    front(&mut app, true);

    answer_both(&mut app);
    let state = app.wait_for("the composer, empty", in_composer);
    assert_eq!(text(&state), "", "{state}");

    // The next request, right after: an impatient letter is a draft, and answers nothing.
    asks(&flow, &mut app, "ask2", Plain);
    comes(&mut app, "point in the next answer input");
    front(&mut app, false);
    app.send_keys("2");
    let state = app.wait_for("the impatient letter", in_composer);
    assert_eq!(text(&state), "2", "{state}");
    front(&mut app, true);
    stays(&mut app, "the letter kept", "2");
    app.send_keys("DEL");
    comes(&mut app, "point in the answer input once more");
    read_whole(&mut app, [1, 1], 2);
    take(&mut app, "RET");
    app.wait_for("the composer once answered", in_composer);
    assert_eq!(answers(&flow).len(), 2);
    end(&flow, app);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn with_a_japanese_source_the_person_goes_to_a_question_and_point_stays_for_the_next() {
    let (flow, mut app) = in_empty_composer("native-question-japanese", &[questions(), name()]);
    source(&mut app, Japanese);
    thread::sleep(LONG);
    // Both requests at once: the second waits behind the first.
    asks(&flow, &mut app, "ask", Japanese);
    flow.scratch.write("ask2", b"");
    stays(&mut app, "a Japanese source", "");
    assert_eq!(question(&app.state())["answering"], false);
    // Another source, and half a second: point goes.
    thread::sleep(LONG);
    source(&mut app, Plain);
    comes(&mut app, "point in the answer input");
    // Japanese told of late, the person having done nothing since: point goes back.
    source(&mut app, Japanese);
    let state = app.wait_for("the composer again", in_composer);
    assert_eq!(question(&state)["answering"], false, "{state}");
    stays(&mut app, "Japanese told late", "");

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
fn a_press_on_the_answer_input_as_it_took_the_composers_place_is_the_composers() {
    let (flow, mut app) = in_empty_composer("native-question-press", &[name()]);
    asks(&flow, &mut app, "ask", Plain);
    let state = comes(&mut app, "point in the answer input");
    front(&mut app, false);
    let input = (state["windows"].as_array().unwrap().iter())
        .find(|window| window["docked"]["slot"] == "composer")
        .unwrap();
    let at = json!({ "row": input["area"]["row"], "column": input["area"]["column"].as_u64().unwrap() + 4 });
    app.call("mouse", Some(json!({ "press": "left", "at": at })));
    app.call("mouse", Some(json!({ "release": "left", "at": at })));
    let state = app.wait_for("the composer", in_composer);
    assert_eq!(question(&state)["answering"], false, "{state}");
    front(&mut app, true);
    stays(&mut app, "the composer pressed on", "");
    app.send_keys("C-c C-j");
    app.wait_for("the answer input", in_answer);
    take(&mut app, "C-c C-k");
    app.wait_for("the composer once declined", in_composer);
    end(&flow, app);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_question_taller_than_its_window_shows_its_head_and_a_letter_from_the_transcript_does_nothing()
{
    let (flow, mut app) = asking("native-question-head", &[tall()]);
    keyboard(&mut app, Plain);
    thread::sleep(LONG);
    asks(&flow, &mut app, "ask", Plain);
    // From the transcript's end, where the window follows.
    comes(&mut app, "point in the answer input");
    // Typed as it comes from the transcript, a letter is neither text nor an answer.
    front(&mut app, false);
    app.send_keys("y");
    let state = app.state();
    assert!(in_answer(&state), "{state}");
    assert_eq!(state["echo"], "Wait a moment, then answer the request");
    front(&mut app, true);
    thread::sleep(LONG);
    assert_eq!(text(&app.state()), "", "nothing typed in the answer input");
    // Its head shows in the transcript.
    app.send_keys("C-g");
    let state = app.wait_for("the transcript", |state| {
        state["buffer"]["name"] == "*claude: proj*"
    });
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
