//! A native session's question whose call the CLI stops waiting for (ADR 0165, part 2; ADR 0182,
//! "Gone otherwise"; ADR 0195): with a fake `claude -p` that asks on its own stream about an
//! `AskUserQuestion` its stream shows, then withdraws the request, or gives the call a result in
//! the stream, as Claude Code does when it gives up on a tool, before the person answers. Its block,
//! its line and its float go; an own answer begun stays in its prompt, which says on `RET` that
//! nothing waits for it, and the call's row says why, so that no answer is lost unseen.
//!
//! Must not depend on: the app's internals; the queue and the wire have their own tests.

use serde_json::json;

use super::super::super::harness::App;
use super::cards::{ask, questions, stream};
use super::{Flow, in_composer, joined, sent, squeezed, text};

/// The fake: as the cards' fake, but asks about the first call `asks.jsonl` holds, and prints
/// `cancel.jsonl` once the flow writes `cancel`, or `result.jsonl` once it writes `result`; what
/// oso answers goes to `answered`.
const STOPPING_FAKE: &str = r#"#!/bin/sh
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
while [ ! -f "$dir/ask" ]; do sleep 0.1; done
head -n 1 "$dir/asks.jsonl"
while [ ! -f "$dir/cancel" ] && [ ! -f "$dir/result" ] && [ ! -f "$dir/go" ]; do sleep 0.1; done
[ -f "$dir/cancel" ] && cat "$dir/cancel.jsonl"
[ -f "$dir/result" ] && cat "$dir/result.jsonl"
while [ ! -f "$dir/go" ]; do sleep 0.1; done
exit "$(cat "$dir/go")"
"#;

/// What the call's row says once the CLI stopped waiting for the person's answer.
const STOPPED: &str = "Claude Code stopped waiting before you answered";

/// A flow whose fake asks about the questions' call `q1` once the flow writes `ask`.
fn flow(test: &str) -> Flow {
    let flow = Flow::with(test, STOPPING_FAKE, &stream());
    let asks = ask(2, "AskUserQuestion", "q1", &questions());
    flow.scratch
        .write("asks.jsonl", format!("{asks}\n").as_bytes());
    flow
}

/// The app, once the questions' float is shown and an own answer begun in its `Other` row's prompt.
fn card_shown(flow: &Flow) -> App {
    let mut app = sent(flow);
    app.wait_for("the calls", |state| {
        state["buffer"]["name"] == "*claude: proj*" && text(state).contains("AskUserQuestion")
    });
    // A Japanese source: point stays until `C-c C-j`.
    super::request::keyboard(&mut app, super::request::Keyboard::Japanese);
    flow.scratch.write("ask", b"");
    app.wait_for("the question's line", |state| {
        super::questions::line_asks(state, 2)
    });
    app.send_keys("C-c C-j");
    app.wait_for("the float", super::questions::in_float);
    // The first question's `Other` row, after its two options.
    app.send_keys("C-n C-n");
    app.wait_for("the mark on Other", |state| {
        state["request"]["spot"] == json!([0, "other"])
    });
    app.send_keys("RET");
    app.wait_for("the own answer's prompt", |state| {
        state["prompts"][0]["prompt"] == "Your answer to \"Size\": "
    });
    app.send_keys(&super::super::super::worktrees::keys("half"));
    app.wait_for("the own answer begun", |state| {
        state["prompts"][0]["text"] == "half"
    });
    app
}

/// Waits until the questions are gone, the own answer's prompt still holding what was begun; then
/// `RET` there says nothing waits for it and where the words are, and point is in the composer.
/// Then reads the transcript: the questions' call's row says [`STOPPED`].
fn closed_with_its_row(app: &mut App) {
    let state = app.wait_for("the questions closed", |state| {
        state["request"].is_null()
            && !(state["windows"].as_array())
                .is_some_and(|windows| windows.iter().any(|w| w["docked"]["slot"] == "request"))
    });
    assert_eq!(
        state["prompts"][0]["text"], "half",
        "what was begun stays: {state}"
    );
    app.send_keys("RET");
    let state = app.wait_for("the prompt closed", |state| {
        in_composer(state) && state["prompts"].as_array().is_none_or(Vec::is_empty)
    });
    assert_eq!(
        state["echo"],
        "What this was written for no longer waits (what you wrote is in the kill ring: C-y yanks \
         it)",
        "{state}"
    );
    assert_eq!(
        text(&state),
        "",
        "the composer, empty: the answer is not put there"
    );
    app.send_keys("C-c C-o");
    // Read joined, as the row wraps in the window.
    app.wait_for("the call's row", |state| {
        state["buffer"]["name"] == "*claude: proj*"
            && squeezed(&joined(state))
                .contains(&format!("AskUserQuestion denied Which size? · {STOPPED}"))
    });
    // Said as the questions went, while the prompt was open.
    let keys = super::super::super::worktrees::keys("*Messages*");
    app.send_keys(&format!("C-x b {keys} RET"));
    let state = app.wait_for("the messages", |state| {
        state["buffer"]["name"] == "*Messages*"
    });
    assert!(
        joined(&state).contains("no longer waits for you"),
        "{state}"
    );
}

/// What oso answered the fake, half a second after the question closed: nothing, as the CLI
/// no longer waits (ADR 0195).
fn answered_nothing(flow: &Flow) {
    std::thread::sleep(std::time::Duration::from_millis(500));
    let answered =
        std::fs::read_to_string(flow.scratch.path().join("answered")).unwrap_or_default();
    assert_eq!(answered, "", "oso wrote no answer");
}

fn end(flow: &Flow, mut app: App) {
    flow.scratch.write("go", b"0");
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_question_the_cli_cancels_closes_and_its_row_says_so() {
    let flow = flow("native-card-cancelled");
    let cancel = json!({"type": "control_cancel_request", "request_id": "req-2"});
    flow.scratch
        .write("cancel.jsonl", format!("{cancel}\n").as_bytes());
    let mut app = card_shown(&flow);
    flow.scratch.write("cancel", b"");
    closed_with_its_row(&mut app);
    // The cancelled request is answered nothing.
    answered_nothing(&flow);
    end(&flow, app);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_question_whose_call_got_its_result_closes_and_its_row_says_so() {
    let flow = flow("native-card-result-first");
    let result = json!({"type": "user", "message": {"content": [{
        "type": "tool_result", "tool_use_id": "q1", "is_error": true,
        "content": "The tool use was rejected.",
    }]}});
    flow.scratch
        .write("result.jsonl", format!("{result}\n").as_bytes());
    let mut app = card_shown(&flow);
    flow.scratch.write("result", b"");
    closed_with_its_row(&mut app);
    // The call got its result: the CLI waits for no answer, and is written none.
    answered_nothing(&flow);
    end(&flow, app);
}
