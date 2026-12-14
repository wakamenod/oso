//! A native session's questions in its conversation (ADR 0182, "Questions"), with the cards' fake
//! asking about two `AskUserQuestion`s its stream shows. A draft is in the composer: the line stands
//! above it, `C-c C-j` puts the choices in the line's place and the answer input in the composer's;
//! a digit takes the option it numbers as `RET` would, once the question and that option were read
//! (ADR 0315), the mark moves with `C-n`, `TAB` marks, a digit marks too, and `RET` gives those
//! marked, one question at a time; the second request, which waited behind the first, has point in
//! its answer input at once and is answered in the person's own words, a digit among them, by
//! `C-c C-c`; the draft comes back with its text; the answers go back in the
//! calls' inputs and the first one's row says them.
//!
//! Must not depend on: the app's internals; what counts as read, the gate and the choices' text have
//! their own tests.

use std::fs;
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

use super::super::super::harness::App;
use super::super::super::worktrees::keys;
use super::cards::{CARDS_FAKE, ask, questions};
use super::request::{Keyboard, asks, until};
use super::{Flow, MESSAGE, in_composer, sent, text};

/// The second request's question.
pub(super) fn name() -> Value {
    json!({"questions": [{
        "question": "Which name?",
        "header": "Name",
        "options": [{"label": "Ann"}, {"label": "Bob"}],
    }]})
}

/// The stream: the message replayed, and the two questions' calls.
fn stream() -> String {
    let lines = [
        json!({"type": "system", "subtype": "init", "cwd": "/w", "session_id": "s", "model": "m"}),
        json!({"type": "user", "isReplay": true, "message": {"content": MESSAGE}}),
        json!({"type": "assistant", "message": {"id": "m1", "content": [
            {"type": "tool_use", "id": "q1", "name": "AskUserQuestion", "input": questions()},
            {"type": "tool_use", "id": "q2", "name": "AskUserQuestion", "input": name()},
        ]}}),
    ];
    let lines: Vec<String> = lines.iter().map(Value::to_string).collect();
    format!("{}\n", lines.join("\n"))
}

/// Whether point is in the session's answer input.
pub(super) fn in_answer(state: &Value) -> bool {
    state["buffer"]["name"] == "*answer: proj*"
}

/// The question's dev state.
pub(super) fn question(state: &Value) -> &Value {
    &state["request"]
}

/// Waits until the question shown is at `place` and all of it was read, its `options` options.
pub(super) fn read_whole(app: &mut App, place: [u64; 2], options: usize) {
    until(app, "the question read", |state| {
        let request = question(state);
        request["place"] == json!(place)
            && request["question_read"] == true
            && request["options_read"].as_array().map(Vec::len) == Some(options)
    });
}

/// Sends `key`, which takes or marks, once the question takes it, again while it says to wait.
pub(super) fn take(app: &mut App, key: &str) {
    for _ in 0..3 {
        until(app, "the question to take an answer", |state| {
            question(state)["takes"] == true
        });
        app.send_keys(key);
        let echo = app.state()["echo"].clone();
        if echo != "Wait a moment, then answer the request" {
            return;
        }
    }
    panic!("the question took no {key}: {}", app.state());
}

/// `C-c C-c` once the answer input gives the person's own words.
fn give(app: &mut App) {
    for _ in 0..3 {
        until(app, "the own answer to be taken", |state| {
            question(state)["gives_own"] == true
        });
        app.send_keys("C-c C-c");
        let echo = app.state()["echo"].clone();
        if echo != "Wait a moment, then answer the request" {
            return;
        }
    }
    panic!("the question took no C-c C-c: {}", app.state());
}

/// The first request's two questions: one option taken once it and the question were read, then two
/// marked and given.
fn answer_the_first(app: &mut App) {
    // The first, its second option taken by its digit once it and the question were read.
    read_whole(app, [1, 2], 2);
    take(app, "2");

    // The second, which takes several: two marked, by `TAB` and by a digit, then given.
    read_whole(app, [2, 2], 3);
    take(app, "TAB");
    app.send_keys("C-n");
    app.wait_for("the mark on Green", |state| question(state)["mark"] == 1);
    take(app, "3");
    app.wait_for("two marked", |state| {
        question(state)["marked"] == json!([0, 2])
            && (question(state)["choices"].as_str())
                .is_some_and(|choices| choices.contains("[x] Red") && choices.contains("[x] Blue"))
    });
    take(app, "RET");
}

/// The next request, which waited already: point is in its answer input as it was in the first's,
/// and it is answered in the person's own words, a digit among them.
fn answer_the_second(app: &mut App) {
    let state = app.wait_for("the second request", |state| {
        (question(state)["line"].as_str()).is_some_and(|line| line.contains("Claude asks"))
            && question(state)["place"] == json!([1, 1])
    });
    assert!(
        in_answer(&state),
        "point stays for the next request: {state}"
    );
    read_whole(app, [1, 1], 2);
    app.send_keys(&keys("Carol 2"));
    let state = app.wait_for("the own answer", |state| {
        question(state)["mark"] == "input" && text(state) == "Carol 2"
    });
    let choices = question(&state)["choices"]
        .as_str()
        .unwrap_or("")
        .to_owned();
    assert!(choices.contains("C-c C-c  answers"), "{choices}");
    give(app);
}

/// The answers went back in the calls' inputs.
fn check_answers(flow: &Flow) {
    let answers: Vec<Value> = flow
        .wait_for_file("answers")
        .lines()
        .map(super::said)
        .collect();
    assert_eq!(answers[0]["behavior"], "allow");
    assert_eq!(
        answers[0]["updatedInput"]["answers"],
        json!({"Which size?": "Large", "Which colors?": "Red, Blue"}),
        "{}",
        answers[0]
    );
    assert_eq!(answers[1]["behavior"], "allow");
    assert_eq!(
        answers[1]["updatedInput"]["answers"],
        json!({"Which name?": "Carol 2"}),
        "{}",
        answers[1]
    );
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn questions_are_answered_from_their_choices_and_in_own_words_over_a_draft() {
    let flow = Flow::with("native-questions", CARDS_FAKE, &stream());
    let asked = [
        ask(2, "AskUserQuestion", "q1", &questions()),
        ask(3, "AskUserQuestion", "q2", &name()),
    ];
    flow.scratch
        .write("asks.jsonl", format!("{}\n", asked.join("\n")).as_bytes());
    let mut app = sent(&flow);
    app.wait_for("the calls", |state| {
        state["buffer"]["name"] == "*claude: proj*" && text(state).contains("Which name?")
    });

    // A draft in the composer, then the questions.
    app.send_keys("i");
    app.wait_for("the composer", in_composer);
    app.send_keys(&keys("half a thought"));
    app.wait_for("the draft", |state| text(state) == "half a thought");
    asks(&flow, &mut app, "ask", Keyboard::Plain);
    flow.scratch.write("ask2", b"");
    // The line stands above the draft, which keeps point: nothing goes by itself over a draft.
    app.wait_for("the question's line", |state| {
        (question(state)["line"].as_str())
            .is_some_and(|line| line.contains("Claude asks 1/2") && line.contains("C-c C-j"))
    });
    thread::sleep(Duration::from_millis(800));
    let state = app.state();
    assert!(in_composer(&state), "point stays in the draft: {state}");
    assert_eq!(text(&state), "half a thought");

    // To the choices and the answer input, over the draft.
    app.send_keys("C-c C-j");
    let state = app.wait_for("the answer input", |state| {
        in_answer(state) && question(state)["answering"] == true
    });
    let choices = question(&state)["choices"]
        .as_str()
        .unwrap_or("")
        .to_owned();
    assert!(choices.contains("RET  takes"), "{choices}");
    assert!(choices.contains("›1 Small"), "{choices}");
    assert!(choices.contains(" 2 Large"), "{choices}");

    answer_the_first(&mut app);
    answer_the_second(&mut app);

    // The draft is back where it was, with its text.
    app.wait_for("the draft back", |state| {
        in_composer(state) && text(state) == "half a thought"
    });

    check_answers(&flow);

    // The first's row says its answers, cut at the transcript's width: under cards (ADR 0298)
    // beside the sessions pane on CI's surface that cuts the last of them.
    app.send_keys("C-c C-o");
    app.wait_for("the answered row", |state| {
        state["buffer"]["name"] == "*claude: proj*"
            && text(state).contains("? AskUserQuestion · Size → Large · Hue → Red")
    });
    let _ = fs::remove_file(flow.scratch.path().join("go"));
    flow.scratch.write("go", b"0");
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}
