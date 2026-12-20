//! A native session's plan card (ADR 0165, step 2e-2), with a fake `claude -p` that asks on its own
//! stream (ADR 0195) about an `AskUserQuestion` and an `ExitPlanMode` its stream shows: the
//! questions, in the conversation (ADR 0182), are declined from their answer input, and the plan,
//! which waited behind them on its card, is denied with a note, from the composer (ADR 0180). The
//! questions' own flow is `questions`.
//!
//! Must not depend on: the app's internals; the card's rules have their own tests.

use std::fs;
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

use super::super::super::harness::App;
use super::super::super::worktrees::keys;
use super::request::until;
use super::{Flow, MESSAGE, card_saying, in_composer, sent, text, wait_for_answers};

/// The fake: as the asking fake, but asks about the requests `asks.jsonl` holds, the first once
/// the flow writes `ask` and the rest once it writes `ask2`, and writes oso's first `wanted=2`
/// answers to `answers`. A request id the flow writes to `cancel` is withdrawn, as the CLI does
/// once it is answered on claude.ai.
pub(super) const CARDS_FAKE: &str = r#"#!/bin/sh
dir='DIR'
for a in "$@"; do printf 'arg %s\n' "$a"; done > "$dir/tmp.$$"
mv "$dir/tmp.$$" "$dir/run.$$"
while IFS= read -r first; do
  case "$first" in *'"control_request"'*) ;; *) break ;; esac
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

/// The composer's chords, which answer a call alone (ADR 0308), answer nothing of what waits, and say
/// where it is answered, in words with `says`.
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
        for shown in ["card", "request"] {
            assert_eq!(state[shown].is_null(), before[shown].is_null(), "{chord}");
        }
    }
}

/// Leaves the card for the composer, where its keys answer only while it holds nothing (ADR
/// 0180): letters typed after one another are text, and `N` alone asks for the note.
fn note_from_the_composer(app: &mut App) {
    app.send_keys("C-x o");
    app.wait_for("the composer", in_composer);
    app.send_keys("x");
    app.send_keys("N");
    app.wait_for("the letters typed", |state| text(state) == "xN");
    chords_answer_nothing(app, "A plan is answered on its card");
    app.send_keys("DEL");
    app.send_keys("DEL");
    // Nor where a letter alone would answer.
    wait_for_answers(app);
    thread::sleep(Duration::from_millis(600));
    chords_answer_nothing(app, "A plan is answered on its card");
    // A key the composer's card does not take yet is typed, not refused: where the quiet moment
    // started again between the look and the key (see `answer_after_quiet`), again.
    for _ in 0..3 {
        wait_for_answers(app);
        app.send_keys("N");
        let state = app.state();
        if state["prompts"][0]["prompt"] == "Deny with a note: " {
            return;
        }
        assert_eq!(text(&state), "N", "typed, or the note's prompt");
        app.send_keys("DEL");
    }
    panic!("the composer's card took no N, typed three times as it took answers");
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
        (state["request"]["line"].as_str()).is_some_and(|line| line.contains("2 questions"))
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
    let plan = card_saying(&mut app, "the plan card", "Claude's plan");
    assert!(
        plan.starts_with("╭─ Claude's plan, as its request gives it "),
        "{plan}"
    );
    assert!(plan.contains("│ Do it. "), "{plan}");
    assert!(plan.contains("\n│ Then test it. "), "{plan}");
    note_from_the_composer(&mut app);
    app.wait_for("the note's prompt", |state| {
        state["prompts"][0]["prompt"] == "Deny with a note: "
    });
    app.send_keys(&keys("not yet"));
    app.send_keys("RET");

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
