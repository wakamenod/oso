//! A native session's questions in their float (ADR 0310, ADR 0315), with the cards' fake asking
//! about two `AskUserQuestion`s its stream shows. A draft is in the composer: the line stands above
//! it, and `C-c C-j` opens all of the first call's questions in one float over the transcript. Once
//! every question was read, a digit picks the option it numbers in the question at the mark, `M-n`
//! goes to the next question, `SPC` and a digit toggle a multi-choice question's options, and
//! `C-c C-c` sends every answer at once. The second request, which waited already, keeps point on
//! its line: its float opens on `C-c C-j`, and it is answered in the person's own words, a digit
//! among them, from its `Other` row's prompt, then sent by `C-c C-c`. The draft comes back with its
//! text, the answers go back in the calls' inputs, and the first one's row says them. A
//! question taller than its float opens on its first row, so that `C-v` alone reads all of it.
//!
//! Must not depend on: the app's internals. What counts as read, the gate and the float's text have
//! their own tests.

use std::fs;
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

use super::super::super::harness::App;
use super::super::super::worktrees::keys;
use super::cards::{CARDS_FAKE, ask, questions};
use super::request::{Keyboard, asks, until};
use super::{Flow, MESSAGE, in_composer, sent, squeezed, text};

/// What the echo area says of a key the gate refused for now: it is pressed again.
const REFUSED_FOR_NOW: [&str; 2] = [
    "Wait a moment, then answer the request",
    "Not drawn yet: press it again",
];

/// The second request's question, with fields beside what it asks.
pub(super) fn name() -> Value {
    json!({"questions": [{
        "question": "Which name?",
        "header": "Name",
        "options": [{"label": "Ann"}, {"label": "Bob", "preview": "Dear Bob,\nhello"}],
    }], "metadata": {"source": "made-up"}, "annotations": {"Which name?": {"notes": "made up"}}})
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

/// Longer than it takes to show a frame of the float after a key.
const FRAME: Duration = Duration::from_millis(400);

/// Whether point is in the session's questions' float, and it shows. The state's `buffer` is the
/// tiled window's beneath it; its `float` says which buffer the float shows.
pub(super) fn in_float(state: &Value) -> bool {
    state["float"] == json!({"buffer": "*questions: proj*", "shown": true})
        && question(state)["float"] == true
}

/// The questions' dev state.
pub(super) fn question(state: &Value) -> &Value {
    &state["request"]
}

/// Whether the float's text holds `row`.
pub(super) fn shows(state: &Value, row: &str) -> bool {
    question(state)["text"]
        .as_str()
        .is_some_and(|text| text.contains(row))
}

/// Waits until every one of the call's `count` questions was read in its float.
pub(super) fn read_all(app: &mut App, count: usize) {
    until(app, "the questions read", |state| {
        question(state)["read"] == json!(vec![true; count])
    });
}

/// Sends `key`, once `ready` says the float takes it, again while the echo area says to wait.
fn pressed(app: &mut App, key: &str, ready: impl Fn(&Value) -> bool) {
    for _ in 0..3 {
        until(app, "the questions to take a key", &ready);
        app.send_keys(key);
        let echo = app.state()["echo"].clone();
        if !REFUSED_FOR_NOW.iter().any(|refused| echo == *refused) {
            return;
        }
    }
    panic!("the questions took no {key}: {}", app.state());
}

/// A digit, `RET` or `SPC` that picks and sends nothing, once a pick is taken.
pub(super) fn pick(app: &mut App, key: &str) {
    pressed(app, key, |state| question(state)["takes_pick"] == true);
}

/// A key that sends or declines, once every question was read and nothing holds a send back.
pub(super) fn send(app: &mut App, key: &str) {
    pressed(app, key, |state| {
        in_float(state)
            && question(state)["refusal"].is_null()
            && (question(state)["read"].as_array())
                .is_some_and(|read| read.iter().all(|read| *read == true))
    });
}

/// The first request's two questions, in one float: the first's second option picked by its digit,
/// then the second's first and third toggled, by `SPC` and by a digit, and all of them sent.
fn answer_the_first(app: &mut App) {
    read_all(app, 2);
    pick(app, "2");
    app.wait_for("Large picked", |state| {
        question(state)["picked"] == json!([[1], []])
    });
    app.send_keys("M-n");
    app.wait_for("the mark on Red", |state| {
        question(state)["spot"] == json!([1, 0])
    });
    pick(app, "SPC");
    pick(app, "3");
    let state = app.wait_for("two toggled", |state| {
        question(state)["picked"] == json!([[1], [0, 2]])
    });
    assert!(shows(&state, "☑  1 Red"), "{state}");
    assert!(shows(&state, "☑  3 Blue"), "{state}");
    assert!(shows(&state, "↵ Send"), "{state}");
    send(app, "C-c C-c");
}

/// Whether the line shows how to answer a call of `count` questions, whose title says what it asks.
pub(super) fn line_asks(state: &Value, count: usize) -> bool {
    let line = question(state)["line"].as_str().unwrap_or_default();
    let asked = question(state)["picked"].as_array().map(Vec::len);
    line.contains("C-c C-j  answers ") && asked == Some(count)
}

/// The next request, which waited already: point goes to its line, not to its float, which opens on
/// `C-c C-j`; it is answered in the person's own words, a digit among them, and sent.
fn answer_the_second(app: &mut App) {
    let state = app.wait_for("the second request", |state| {
        line_asks(state, 1) && question(state)["picked"] == json!([[]])
    });
    assert_eq!(state["buffer"]["name"], "*request: proj*", "{state}");
    assert_eq!(question(&state)["float"], false, "{state}");
    app.send_keys("C-c C-j");
    let state = app.wait_for("the second float", in_float);
    // What it gives beside its question is there to be read, as it goes back with the answer.
    for row in [
        "also preview",
        "Dear Bob,",
        "also metadata",
        "\"source\": \"made-up\"",
    ] {
        assert!(shows(&state, row), "{row}: {state}");
    }
    assert!(!shows(&state, "annotations"), "never sent: {state}");
    read_all(app, 1);
    // `Other` is the row after the two options; `RET` there asks for the person's words.
    app.send_keys("C-n C-n");
    app.wait_for("the mark on Other", |state| {
        question(state)["spot"] == json!([0, "other"])
    });
    app.send_keys("RET");
    app.wait_for("the own answer's prompt", |state| {
        state["prompts"][0]["prompt"] == "Your answer to \"Name\": "
    });
    app.send_keys(&keys("Carol 2"));
    app.wait_for("the own answer typed", |state| {
        state["prompts"][0]["text"] == "Carol 2"
    });
    app.send_keys("RET");
    let state = app.wait_for("the own answer kept", |state| {
        in_float(state) && question(state)["own"] == json!([true])
    });
    assert_eq!(state["echo"], "C-c C-c sends your answer", "{state}");
    send(app, "C-c C-c");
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
    assert_eq!(answers[1]["updatedInput"]["metadata"], name()["metadata"]);
    // Notes on the answers are the person's alone.
    assert_eq!(answers[1]["updatedInput"].get("annotations"), None);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn questions_are_answered_in_their_float_and_in_own_words_over_a_draft() {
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
    // The line is under the draft, which keeps point: nothing goes by itself over a draft.
    app.wait_for("the questions' line", |state| line_asks(state, 2));
    thread::sleep(Duration::from_millis(800));
    let state = app.state();
    assert!(in_composer(&state), "point stays in the draft: {state}");
    assert_eq!(text(&state), "half a thought");
    assert_eq!(question(&state)["float"], false, "{state}");

    // All of the call's questions in one float, over the draft.
    app.send_keys("C-c C-j");
    let state = app.wait_for("the float", in_float);
    assert_eq!(question(&state)["spot"], json!([0, 0]), "{state}");
    for row in [
        "Size",
        "Which size?",
        "○  1 Small",
        "○  2 Large",
        "Hue",
        "☐  3 Blue",
    ] {
        assert!(shows(&state, row), "{row}: {state}");
    }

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
            && squeezed(&text(state)).contains("… AskUserQuestion Size → Large · Hue → Red")
    });
    let _ = fs::remove_file(flow.scratch.path().join("go"));
    flow.scratch.write("go", b"0");
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

/// Reads the call's `count` questions with `C-v` alone, less than a page a frame: never back up to a start
/// that was out of view.
pub(super) fn read_down(app: &mut App, count: usize) {
    for _ in 0..40 {
        // Read only in front, as the person may use the screen.
        app.call("focus", Some(json!({ "focused": true })));
        thread::sleep(FRAME);
        if question(&app.state())["read"] == json!(vec![true; count]) {
            break;
        }
        app.send_keys("C-v");
    }
    read_all(app, count);
}

/// A question of about 2,000 bytes, after one of two words if `second`: the float is open, `keys` are
/// typed, and `C-v` alone then reads all of it, which its start above the view would not let it.
fn is_read_down(name: &str, second: bool, keys: &[&str]) {
    let long = "A migration that rewrites every row of the table. ".repeat(40);
    let one = |text: &str| json!({"question": text, "header": "Plan", "options": [{"label": "Yes"}, {"label": "No"}]});
    let mut questions = vec![one(&long)];
    let mut wanted = serde_json::Map::from_iter([(long.clone(), json!("No"))]);
    if second {
        questions.insert(0, one("Which one?"));
        wanted.insert("Which one?".to_owned(), json!("Yes"));
    }
    let count = questions.len();
    let asked = json!({ "questions": questions });
    let call = json!({"type": "assistant", "message": {"id": "m1", "content": [
        {"type": "tool_use", "id": "q1", "name": "AskUserQuestion", "input": asked},
    ]}});
    let stream = stream();
    let begins: Vec<&str> = stream.lines().take(2).collect();
    let stream = format!("{}\n{call}\n", begins.join("\n"));
    let fake = CARDS_FAKE.replace("wanted=2", "wanted=1");
    let flow = Flow::with(name, &fake, &stream);
    flow.scratch.write("ask2", b"");
    let ask = ask(2, "AskUserQuestion", "q1", &asked);
    (flow.scratch).write("asks.jsonl", format!("{ask}\n").as_bytes());
    let mut app = sent(&flow);
    app.wait_for("the call", |state| {
        state["buffer"]["name"] == "*claude: proj*" && text(state).contains("AskUserQuestion")
    });
    asks(&flow, &mut app, "ask", Keyboard::Plain);
    app.wait_for("the questions' line", |state| line_asks(state, count));
    app.send_keys("C-c C-j");
    app.wait_for("the float", in_float);

    // Each key is typed over a frame that showed the one before, as a digit picks nothing else.
    for key in keys {
        thread::sleep(FRAME);
        app.send_keys(key);
    }
    read_down(&mut app, count);
    // The mark was left on its first option: a digit takes the one it numbers once that is in view.
    send(&mut app, "2");
    if second {
        send(&mut app, "C-c C-c");
    }
    let answers = flow.wait_for_file("answers");
    let answer = super::said(answers.lines().next().unwrap());
    assert_eq!(answer["updatedInput"]["answers"], json!(wanted));
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_question_taller_than_its_float_is_read_down_from_its_first_row() {
    is_read_down("native-long-question", false, &[]);
}

/// The send goes to the question with no answer yet, whose middle was never in view.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_send_shows_a_long_question_with_no_answer_from_its_first_row() {
    is_read_down("native-long-unanswered", true, &["1", "C-c C-c"]);
}

/// The first `2` brings the option into view and the next picks it; the send goes to what was not read.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_send_shows_a_long_question_not_read_from_its_first_row() {
    let keys = ["1", "M-n", "2", "2", "C-c C-c"];
    is_read_down("native-long-unread", true, &keys);
}
