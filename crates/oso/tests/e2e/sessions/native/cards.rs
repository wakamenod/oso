//! A native session's plan that waits (ADR 0353), with a fake `claude -p` that asks on its own
//! stream (ADR 0195) about an `AskUserQuestion` and an `ExitPlanMode` its stream shows: the
//! questions, in the conversation (ADR 0182), are declined from their answer input, and the plan,
//! which waited behind them, is denied with a note, from the composer (ADR 0308). The
//! questions' own flow is `questions`. And two plans are answered from the composer, over a draft.
//!
//! Must not depend on: the app's internals; what a plan's block and its line say have their own tests.

use std::fs;
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

use super::super::super::harness::App;
use super::super::super::worktrees::keys;
use super::request::{answer, until};
use super::{Flow, MESSAGE, in_composer, plan_saying, sent, text};

/// The fake: as the asking fake, but asks about the requests `asks.jsonl` holds, the first once
/// the flow writes `ask` and the rest once it writes `ask2`, and writes oso's first `wanted=2`
/// answers to `answers`. A request id the flow writes to `cancel` is withdrawn, as the CLI does
/// once it is answered on claude.ai.
pub(super) const CARDS_FAKE: &str = r#"#!/bin/sh
dir='DIR'
# A request of oso's is refused at once: a restart waits for its answer.
refuse() {
  printf '{"type":"control_response","response":{"subtype":"error","request_id":"%s","error":"unsupported"}}\n' \
    "$(printf '%s\n' "$1" | sed 's/.*"request_id":"\([^"]*\)".*/\1/')"
}
for a in "$@"; do printf 'arg %s\n' "$a"; done > "$dir/tmp.$$"
mv "$dir/tmp.$$" "$dir/run.$$"
while IFS= read -r first; do
  case "$first" in *'"control_request"'*) refuse "$first" ;; *) break ;; esac
done
cat "$dir/stream.jsonl"
READ_ANSWERS
cancel() {
  if [ -f "$dir/cancel" ]; then
    printf '{"type":"control_cancel_request","request_id":"%s"}\n' "$(cat "$dir/cancel")"
    rm -f "$dir/cancel"
  fi
}
while [ ! -f "$dir/ask" ]; do sleep 0.1; done
head -n 1 "$dir/asks.jsonl"
while [ ! -f "$dir/ask2" ]; do cancel; sleep 0.1; done
tail -n +2 "$dir/asks.jsonl"
wanted=2
while [ "$(answers)" -lt "$wanted" ] && [ ! -f "$dir/go" ]; do cancel; sleep 0.1; done
if [ "$(answers)" -ge "$wanted" ]; then
  head -n "$wanted" "$dir/answered" > "$dir/partial"
  mv "$dir/partial" "$dir/answers"
fi
while [ ! -f "$dir/go" ]; do sleep 0.1; done
exit "$(cat "$dir/go")"
"#;

/// The questions the fake's `AskUserQuestion` asks.
pub(super) fn questions() -> Value {
    json!({"questions": [
        {
            "question": "Which size?",
            "header": "Size",
            "multiSelect": false,
            "options": [
                {"label": "Small", "description": "Small size"},
                {"label": "Large", "description": "Large size"},
            ],
        },
        {
            "question": "Which colors?",
            "header": "Hue",
            "multiSelect": true,
            "options": [{"label": "Red"}, {"label": "Green"}, {"label": "Blue"}],
        },
    ]})
}

/// The stream: the message replayed, and the two calls, the plan's with no input, as the CLI
/// writes it (measured).
pub(super) fn stream() -> String {
    let lines = [
        json!({"type": "system", "subtype": "init", "cwd": "/w", "session_id": "s", "model": "m"}),
        json!({"type": "user", "isReplay": true, "message": {"content": MESSAGE}}),
        json!({"type": "assistant", "message": {"id": "m1", "content": [
            {"type": "tool_use", "id": "q1", "name": "AskUserQuestion", "input": questions()},
            {"type": "tool_use", "id": "p1", "name": "ExitPlanMode", "input": {}},
        ]}}),
    ];
    let lines: Vec<String> = lines.iter().map(Value::to_string).collect();
    format!("{}\n", lines.join("\n"))
}

/// The fake's request `req-N` about `name`'s call `id` with `input`, as the CLI writes it.
pub(super) fn ask(n: u64, name: &str, id: &str, input: &Value) -> String {
    super::can_use_tool(n, name, id, input)
}

fn takes_answer(state: &Value) -> bool {
    state["request"]["takes_answer"] == true
}

/// The composer's chords answer nothing of the questions that wait, and say where they are answered, in
/// words with `says` (ADR 0308).
fn chords_answer_nothing(app: &mut App, says: &str) {
    for chord in ["C-c y", "C-c d", "C-c D"] {
        let before = app.state();
        assert!(in_composer(&before), "{before}");
        app.send_keys(chord);
        let state = app.state();
        let echo = state["echo"].as_str().unwrap_or_default();
        assert!(echo.contains(says), "{chord}: {state}");
        assert_eq!(text(&state), text(&before), "{chord}");
        assert_eq!(state["prompts"], json!([]), "{chord}");
        assert_eq!(state["request"], before["request"], "{chord}");
    }
}

/// The plan that says `plan` waits, with point in the composer, which it leaves there: what its line says.
fn said_of(app: &mut App, plan: &str) -> String {
    let state = until(app, "the plan over the composer", |state| {
        let says = state["request"]["text"].as_str().unwrap_or_default();
        state["request"]["plan"] == true && says.contains(plan)
    });
    assert!(in_composer(&state), "{state}");
    let line = state["request"]["line"].as_str().unwrap_or_default();
    line.to_owned()
}

/// Leaves the line for the composer, where a letter is text, also where it was an answer with nothing
/// written (ADR 0180), and the chords answer over the draft (ADR 0308).
fn note_from_the_composer(app: &mut App) {
    app.send_keys("C-x o");
    app.wait_for("the composer", in_composer);
    for (key, typed) in [("y", "y"), ("N", "yN"), ("n", "yNn")] {
        until(app, "the plan to take an answer", takes_answer);
        app.send_keys(key);
        let state = app.state();
        assert_eq!(text(&state), typed, "{state}");
        assert_eq!(state["prompts"], json!([]), "{state}");
    }
    let says = said_of(app, "Then test it.");
    assert!(says.contains("C-c D ") && !says.contains(" RET "), "{says}");
    // Unread, its line alone asks.
    until(app, "the plan to take an answer", takes_answer);
    app.send_keys("C-u C-c y");
    let state = app.state();
    let echo = state["echo"].as_str().unwrap_or_default();
    assert!(
        echo.starts_with("Not from here: C-c C-j goes to the plan"),
        "{state}"
    );
    answer(app, "C-c D");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn questions_are_declined_and_a_plan_waiting_behind_them_is_denied_with_a_note() {
    let flow = Flow::with("native-cards", CARDS_FAKE, &stream());
    let plan = json!({"plan": "Do it.\nThen test it.", "planFilePath": "/plans/p.md"});
    let asks = [
        ask(2, "AskUserQuestion", "q1", &questions()),
        ask(3, "ExitPlanMode", "p1", &plan),
    ];
    flow.scratch
        .write("asks.jsonl", format!("{}\n", asks.join("\n")).as_bytes());
    let mut app = sent(&flow);
    app.wait_for("the calls", |state| {
        state["buffer"]["name"] == "*claude: proj*" && text(state).contains("ExitPlanMode")
    });
    // A Japanese source: point stays until `C-c C-j`.
    super::request::keyboard(&mut app, super::request::Keyboard::Japanese);
    flow.scratch.write("ask", b"");

    // The questions, in the conversation: declined from their float. The plan's call is asked
    // meanwhile, as it was on a slow runner: it waits behind them.
    app.wait_for("the questions' line", |state| {
        super::questions::line_asks(state, 2)
    });
    app.send_keys("i");
    app.wait_for("the composer", in_composer);
    thread::sleep(Duration::from_millis(600));
    chords_answer_nothing(&mut app, "Questions are answered in their float");
    app.send_keys("C-c C-o");
    flow.scratch.write("ask2", b"");
    app.send_keys("C-c C-j");
    app.wait_for("the float", super::questions::in_float);
    for _ in 0..3 {
        until(&mut app, "the questions to take a decline", |state| {
            state["request"]["float"] == true && state["request"]["refusal"].is_null()
        });
        app.send_keys("C-c C-k");
        if app.state()["echo"] != "Wait a moment, then answer the request" {
            break;
        }
    }

    // The plan, which waited behind them, as the request gives it, denied with a note.
    let plan = plan_saying(&mut app, "the plan", "Do it.");
    assert!(plan.starts_with("  Do it.\n  Then test it."), "{plan}");
    app.send_keys("C-c C-o");
    let state = app.wait_for("the transcript", |state| {
        state["buffer"]["name"] == "*claude: proj*"
    });
    let shown = text(&state);
    assert!(
        shown.contains("\n⚠ Claude asks to approve a plan") && shown.contains("\n  Then test it."),
        "{shown}"
    );
    app.send_keys("C-c C-j");
    app.wait_for("point on the line", super::request::on_line);
    note_from_the_composer(&mut app);
    app.wait_for("the note's prompt", |state| {
        state["prompts"][0]["prompt"] == "Deny with a note: "
    });
    app.send_keys(&keys("not yet"));
    app.send_keys("RET");
    let state = app.wait_for("the draft, as it was", in_composer);
    assert_eq!(text(&state), "yNn");

    let answers: Vec<Value> = flow
        .wait_for_file("answers")
        .lines()
        .map(super::said)
        .collect();
    assert_eq!(answers[0]["behavior"], "deny", "{}", answers[0]);
    assert!(
        (answers[0]["message"].as_str()).is_some_and(|m| m.contains("declined")),
        "{}",
        answers[0]
    );
    assert_eq!(answers[1]["behavior"], "deny");
    assert!(
        answers[1]["message"].as_str().unwrap().ends_with("not yet"),
        "{}",
        answers[1]
    );

    let _ = fs::remove_file(flow.scratch.path().join("go"));
    flow.scratch.write("go", b"0");
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

/// `C-c y` approves a plan from the composer, over a draft that stays with point in it, and not as the
/// plan shows; `C-c d` declines the next (ADR 0308).
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_plan_is_approved_from_the_composer_over_a_draft() {
    let plans = ["p1", "p2"].map(|id| {
        let plan = json!({"plan": format!("Do {id}."), "planFilePath": "/plans/p.md"});
        (id, plan)
    });
    let calls = (plans.iter())
        .map(|(id, _)| json!({"type": "tool_use", "id": id, "name": "ExitPlanMode", "input": {}}));
    let lines = [
        json!({"type": "system", "subtype": "init", "cwd": "/w", "session_id": "s", "model": "m"}),
        json!({"type": "user", "isReplay": true, "message": {"content": MESSAGE}}),
        json!({"type": "assistant", "message": {"id": "m1", "content": calls.collect::<Vec<_>>()}}),
    ];
    let stream: Vec<String> = lines.iter().map(Value::to_string).collect();
    let flow = Flow::with(
        "native-plan-chords",
        CARDS_FAKE,
        &format!("{}\n", stream.join("\n")),
    );
    let asks: Vec<String> = (plans.iter().zip(2..))
        .map(|((id, plan), n)| ask(n, "ExitPlanMode", id, plan))
        .collect();
    flow.scratch
        .write("asks.jsonl", format!("{}\n", asks.join("\n")).as_bytes());
    let mut app = sent(&flow);
    app.wait_for("the calls", |state| {
        state["buffer"]["name"] == "*claude: proj*" && text(state).contains("ExitPlanMode")
    });
    super::request::keyboard(&mut app, super::request::Keyboard::Plain);
    app.send_keys("i");
    app.wait_for("the composer", in_composer);
    app.send_keys(&keys("a draft"));
    app.send_keys("C-b C-b");
    let draft = |state: &Value| (text(state), state["cursor"]["offset"].clone());
    let before = draft(&app.state());

    // A chord begun before the plan showed approves it not, however late it ends.
    app.send_keys("C-c");
    flow.scratch.write("ask", b"");
    said_of(&mut app, "Do p1.");
    thread::sleep(Duration::from_millis(900));
    app.send_keys("y");
    let state = app.state();
    assert_eq!(state["request"]["refusal"], "Wait", "{state}");
    assert_eq!(state["request"]["plan"], true, "{state}");
    assert_eq!(draft(&state), before);
    until(&mut app, "the plan read", |state| {
        state["request"]["allows"] == true
    });
    answer(&mut app, "C-c y");
    flow.scratch.write("ask2", b"");
    said_of(&mut app, "Do p2.");
    assert_eq!(draft(&app.state()), before);
    answer(&mut app, "C-c d");

    let answers: Vec<Value> = (flow.wait_for_file("answers").lines())
        .map(super::said)
        .collect();
    assert_eq!(answers[0]["behavior"], "allow", "{answers:?}");
    assert_eq!(answers[1]["behavior"], "deny", "{answers:?}");
    let state = app.state();
    assert!(in_composer(&state), "{state}");
    assert_eq!(draft(&state), before);
    flow.scratch.write("go", b"0");
    let _ = app.exchange("exit", None);
}
