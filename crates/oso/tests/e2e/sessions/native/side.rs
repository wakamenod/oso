//! A native session's side questions (ADR 0239), with a fake `claude -p` that answers
//! `initialize` and each `side_question` by the id it was asked with: `/btw` in the composer
//! asks beside the conversation and shows `*btw: NAME*` in the float, never sending a message;
//! `k` cancels; an answer that comes while the float is closed says so in the echo area and
//! marks the footer until `C-c a q` shows it; a follow-up sends the answered exchanges back
//! in `history`; and from a file's buffer, `C-c a q` reads which running session first.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test: the lines, the
//! rules and the text drawn have their own tests.

use std::fs;
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

use super::super::super::harness::App;
use super::super::super::spaces::trust_restricted;
use super::super::super::worktrees::keys;
use super::{Flow, in_composer, text};

/// The fake: each control request it is given goes to `control`, a line each. It answers
/// `initialize` with one command, and a side question at once with `4271`, or for one that
/// says `slow` never, or for one that says `later` once the flow writes `go.answer`. Each
/// message `M` goes to `sent.M`, unanswered.
const SIDE_FAKE: &str = r#"#!/bin/sh
dir='DIR'
m=0
answer() {
  printf '{"type":"control_response","response":{"subtype":"success","request_id":"%s","response":{"response":"4271","synthetic":false}}}\n' "$1"
}
while IFS= read -r line; do
  case "$line" in
    *'"control_request"'*|*'"control_cancel_request"'*)
      printf '%s\n' "$line" >> "$dir/control"
      id=$(printf '%s\n' "$line" | sed 's/.*"request_id":"\([^"]*\)".*/\1/')
      case "$line" in
        *'"initialize"'*)
          printf '%s\n' '{"type":"control_response","response":{"subtype":"success","request_id":"oso-0","response":{"commands":[{"name":"model","description":"Set the model","argumentHint":""}]}}}' ;;
        *'"side_question"'*)
          case "$line" in
            *'"question":"slow'*) ;;
            *'"question":"later'*)
              ( while [ ! -f "$dir/go.answer" ]; do sleep 0.1; done; answer "$id" ) & ;;
            *) answer "$id" ;;
          esac ;;
      esac
      continue ;;
  esac
  m=$((m+1))
  printf '%s\n' "$line" > "$dir/sent.$m"
done
"#;

/// Each control request the fake was given, in order.
fn control(flow: &Flow) -> Vec<Value> {
    let text = fs::read_to_string(flow.scratch.path().join("control")).unwrap_or_default();
    (text.lines())
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

/// The side questions the fake was given, each its request's body.
fn asked(flow: &Flow) -> Vec<Value> {
    (control(flow).into_iter())
        .filter(|line| line["request"]["subtype"] == "side_question")
        .map(|line| line["request"].clone())
        .collect()
}

/// Writes `/btw` in the composer, `C-g` leaving the `/` the commands' prompt opens on.
fn btw(app: &mut App) {
    app.send_keys("/ C-g");
    app.wait_for("the slash typed", |state| {
        in_composer(state) && text(state) == "/"
    });
    app.send_keys(&keys("btw"));
}

/// Writes `question` after `/btw` in the composer, and sends it: again as long as oso keeps it there
/// because the fake, on a slow machine, has yet to answer `initialize` or the question before (ADR
/// 0239, Q3).
fn ask(app: &mut App, question: &str) {
    btw(app);
    app.send_keys(&keys(&format!(" {question}")));
    app.wait_for("the question typed", |state| {
        text(state).ends_with(question)
    });
    for _ in 0..200 {
        app.send_keys("C-c C-c");
        let state = app.wait_for("the question sent or kept", |state| {
            !state["float"].is_null() || text(state).ends_with(question)
        });
        if !state["float"].is_null() {
            return;
        }
        // The next key clears this, so that it stands for the one before, answered meanwhile or not.
        let echo = state["echo"].as_str().unwrap_or_default();
        assert!(
            echo.starts_with("Not asked: the session is starting")
                || echo.starts_with("A side question is being answered")
                || echo.starts_with("Side question answered"),
            "{echo}"
        );
        thread::sleep(Duration::from_millis(100));
    }
    panic!("{question:?} was never sent");
}

/// Waits for the float to show `*btw: proj*`.
fn float_shown(app: &mut App) -> Value {
    app.wait_for("the side questions' float", |state| {
        state["float"] == json!({ "buffer": "*btw: proj*", "shown": true })
    })
}

/// Closes the float with `q`, back to the composer.
fn close(app: &mut App) {
    app.send_keys("q");
    app.wait_for("the float closed", |state| {
        state["float"].is_null() && in_composer(state)
    });
}

fn footer(state: &Value) -> &str {
    state["footer"].as_str().unwrap_or_default()
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn btw_asks_beside_the_conversation_and_its_answer_shows_in_a_float() {
    let flow = Flow::with("native-side", SIDE_FAKE, "");
    let mut app = flow.start();
    app.open_file(&flow.project.join("notes.md"));
    trust_restricted(&mut app, "proj");
    app.run_command("claude", None).unwrap();
    app.wait_for("the composer", in_composer);
    flow.wait_for_file("control");

    // Asked and answered at once: the float shows it, and no message went.
    ask(&mut app, "what number?");
    let state = float_shown(&mut app);
    assert_eq!(
        text(&state),
        "",
        "the float's text is withheld from the socket"
    );
    app.wait_for("the question asked", |_| asked(&flow).len() == 1);
    assert_eq!(
        asked(&flow)[0],
        json!({ "subtype": "side_question", "question": "what number?" })
    );
    close(&mut app);
    assert_eq!(text(&app.state()), "", "the composer was cleared");

    // A bare `/btw` opens them again, keeping what the composer holds.
    btw(&mut app);
    app.wait_for("/btw typed", |state| text(state) == "/btw");
    app.send_keys("C-c C-c");
    float_shown(&mut app);
    close(&mut app);
    assert_eq!(text(&app.state()), "/btw");
    app.send_keys("C-a C-k");

    // One never answered: `k` cancels it, by its id.
    ask(&mut app, "slow one");
    float_shown(&mut app);
    app.wait_for("the slow one asked", |_| asked(&flow).len() == 2);
    app.send_keys("k");
    app.wait_for("its cancel", |_| {
        control(&flow)
            .last()
            .is_some_and(|line| line["type"] == "control_cancel_request")
    });
    let lines = control(&flow);
    let cancel = lines.last().unwrap();
    assert_eq!(cancel["request_id"], lines[lines.len() - 2]["request_id"]);
    close(&mut app);

    // Answered while the float is closed: the echo area and the footer say so, until `C-c a q`
    // shows it. It went with the answered exchange in `history`, not the cancelled one.
    ask(&mut app, "later please");
    float_shown(&mut app);
    close(&mut app);
    app.wait_for("the later one asked", |_| asked(&flow).len() == 3);
    assert_eq!(
        asked(&flow)[2]["history"],
        json!([{ "question": "what number?", "response": "4271" }])
    );
    fs::write(flow.scratch.path().join("go.answer"), "").unwrap();
    let state = app.wait_for("the answer said", |state| {
        state["echo"] == "Side question answered in proj: C-c a q"
    });
    assert!(footer(&state).contains("btw ✓"), "{}", footer(&state));
    assert!(
        state["float"].is_null(),
        "the float does not open by itself"
    );
    app.send_keys("C-c a q");
    let state = float_shown(&mut app);
    assert!(!footer(&state).contains("btw ✓"), "{}", footer(&state));
    close(&mut app);

    picked_from_a_file(&mut app, &flow);

    // Nothing was sent to the conversation.
    assert!(
        !flow.scratch.path().join("sent.1").exists(),
        "a side question is no message"
    );
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

/// From a file's buffer, `C-c a q` reads which running session, and shows its float.
fn picked_from_a_file(app: &mut App, flow: &Flow) {
    app.open_file(&flow.project.join("notes.md"));
    app.wait_for("the file", |state| state["buffer"]["name"] == "notes.md");
    app.send_keys("C-c a q");
    let state = app.wait_for("the session picker", |state| {
        state["prompts"][0]["prompt"] == "Side question in session:"
    });
    assert_eq!(
        state["prompts"][0]["completion"]["rows"],
        json!(["proj"]),
        "{state}"
    );
    app.send_keys("RET");
    float_shown(app);
    app.send_keys("q");
    app.wait_for("the float closed", |state| state["float"].is_null());
}
