//! A native transcript follows the conversation's end (ADR 0165, part 1b-1) while its composer
//! is selected and while it is not shown, with a fake `claude -p` that replies to each message
//! with the lines the flow wrote; the wheel away from the end stops it, and the wheel back to
//! the end, or a send, starts it again.
//!
//! Must not depend on: the app's internals; which windows follow has its own tests.

use serde_json::{Value, json};

use super::super::super::harness::App;
use super::super::super::spaces::trust_restricted;
use super::super::super::worktrees::keys;
use super::{Flow, in_composer, selected_composer, text};

/// The fake: for its input's line `N`, from 1, it replays the message, writes it to `sent.N`,
/// and once the flow writes `release.N`, gives `reply.N`, which the flow wrote, and the turn's
/// end. It exits once its input ends.
const FOLLOW_FAKE: &str = r#"#!/bin/sh
dir='DIR'
# A request of oso's is refused at once: a restart waits for its answer.
refuse() {
  printf '{"type":"control_response","response":{"subtype":"error","request_id":"%s","error":"unsupported"}}\n' \
    "$(printf '%s\n' "$1" | sed 's/.*"request_id":"\([^"]*\)".*/\1/')"
}
printf '%s\n' '{"type":"system","subtype":"init","cwd":"/w","session_id":"s","model":"m"}'
n=0
while IFS= read -r line; do
  case "$line" in *'"control_request"'*) refuse "$line"; continue ;; esac
  n=$((n+1))
  said=$(printf '%s\n' "$line" | sed 's/.*"content":"\([^"]*\)".*/\1/')
  printf '{"type":"user","isReplay":true,"message":{"content":"%s"}}\n' "$said"
  printf '%s\n' "$said" > "$dir/sent.$n"
  while [ ! -f "$dir/release.$n" ]; do sleep 0.1; done
  cat "$dir/reply.$n"
  printf '{"type":"result","subtype":"success","duration_ms":10}\n'
done
"#;

/// The transcript's window, above its composer, which is selected.
fn transcript(state: &Value) -> &Value {
    let host = &selected_composer(state).expect("the composer")["docked"]["host"];
    (state["windows"].as_array().into_iter().flatten())
        .find(|window| window["docked"].is_null() && window["buffer"] == *host)
        .expect("the transcript's window")
}

/// Every window of the tree on the session's transcript, its composer selected.
fn transcript_windows(state: &Value) -> Vec<&Value> {
    let host = &selected_composer(state).expect("the composer")["docked"]["host"];
    (state["windows"].as_array().into_iter().flatten())
        .filter(|window| window["docked"].is_null() && window["buffer"] == *host)
        .collect()
}

fn top(state: &Value) -> u64 {
    transcript(state)["scroll"]["top"].as_u64().unwrap_or(0)
}

/// Writes the reply to message `n`, 60 lines, and sends `said`, which is it.
fn say(flow: &Flow, app: &mut App, n: usize, said: &str) {
    let lines: Vec<String> = (1..=60).map(|i| format!("reply {n} line {i}.")).collect();
    let reply = json!({ "type": "assistant", "message": { "id": format!("m{n}"), "content": [
        { "type": "text", "text": lines.join("\n") },
    ] } });
    (flow.scratch).write(&format!("reply.{n}"), format!("{reply}\n").as_bytes());
    app.send_keys(&keys(said));
    app.send_keys("C-c C-c");
    assert_eq!(flow.wait_for_file(&format!("sent.{n}")).trim(), said);
}

/// Wheels the transcript's window by `notches`, away from the end if positive.
fn wheel(app: &mut App, notches: i64) {
    let state = app.state();
    let area = &transcript(&state)["area"];
    let at = json!({ "row": area["row"], "column": area["column"].as_u64().unwrap_or(0) + 4 });
    app.call("wheel", Some(json!({ "lines": [0, notches], "at": at })));
}

/// The transcript, once its window, not selected, is past row `past`; then what it shows there,
/// without its view having moved.
fn shown_past(app: &mut App, past: u64) -> String {
    let state = app.wait_for("the transcript followed", |state| {
        in_composer(state) && top(state) > past
    });
    let before = top(&state);
    app.send_keys("C-c C-o");
    let state = app.wait_for("the transcript", |state| {
        state["buffer"]["name"] == "*claude: proj*"
    });
    assert_eq!(state["scroll"]["top"], before, "it was there already");
    let shown = text(&state);
    app.send_keys("i");
    app.wait_for("the composer", in_composer);
    shown
}

/// A flow named `test` whose session runs, its composer selected.
fn started(test: &str) -> (Flow, App) {
    let flow = Flow::with(test, FOLLOW_FAKE, "");
    let mut app = flow.start();
    app.open_file(&flow.project.join("notes.md"));
    trust_restricted(&mut app, "proj");
    app.wait_for("the project trusted", |state| {
        (state["modeline"].as_str()).is_some_and(|modeline| !modeline.contains("restricted"))
    });
    app.run_command("claude", None).unwrap();
    app.wait_for("the composer", in_composer);
    (flow, app)
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_transcript_follows_behind_its_composer_until_the_wheel_leaves_its_end() {
    let (flow, mut app) = started("native-follow");
    say(&flow, &mut app, 1, "one");
    assert_eq!(top(&app.state()), 0);
    super::end_turn(&flow, &mut app, "release.1");
    let shown = shown_past(&mut app, 0);
    assert!(shown.contains("reply 1 line 60."), "{shown}");

    // The wheel leaves the end: the turn's rows move nothing, and the wheel back follows again.
    say(&flow, &mut app, 2, "two");
    wheel(&mut app, 4);
    let away = top(&app.state());
    super::end_turn(&flow, &mut app, "release.2");
    assert_eq!(top(&app.state()), away, "a reader is not moved");
    wheel(&mut app, -100);
    let shown = shown_past(&mut app, away);
    assert!(shown.contains("reply 2 line 60."), "{shown}");

    // So does a send.
    wheel(&mut app, 8);
    let away = top(&app.state());
    say(&flow, &mut app, 3, "three");
    super::end_turn(&flow, &mut app, "release.3");
    let shown = shown_past(&mut app, away + 60);
    assert!(shown.contains("reply 3 line 60."), "{shown}");

    // Rows that come while the window shows another buffer, from the end it left.
    say(&flow, &mut app, 4, "four");
    app.open_file(&flow.project.join("notes.md"));
    super::end_turn(&flow, &mut app, "release.4");
    super::restart::show_transcript(&mut app);
    super::conversation(&mut app, "*claude: proj*");
    let state = app.wait_for("the transcript's end", |state| {
        text(state).contains("reply 4 line 60.")
    });
    assert_eq!(state["buffer"]["name"], "*claude: proj*");
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_send_beside_a_reader_moves_the_carrier_alone_and_point_keeps_its_queued_message() {
    let (flow, mut app) = started("native-follow-beside");
    say(&flow, &mut app, 1, "one");
    super::end_turn(&flow, &mut app, "release.1");
    shown_past(&mut app, 0);

    // Side by side, the window that carries the composer follows a send; a reader stays.
    app.send_keys("C-x 3");
    app.send_keys("i");
    let state = app.wait_for("the composer", in_composer);
    let carrier = transcript_windows(&state)
        .into_iter()
        .find(|window| {
            // The composer floats inside its carrier's columns (ADR 0308).
            let at = |window: &Value| window["area"]["column"].as_u64().unwrap_or(0);
            let width = window["area"]["columns"].as_u64().unwrap_or(0);
            let composer = at(selected_composer(&state).unwrap());
            at(window) < composer && composer < at(window) + width
        })
        .expect("the carrier")["id"]
        .clone();
    for window in transcript_windows(&state) {
        let at = json!({ "row": window["area"]["row"], "column": window["area"]["column"] });
        app.call("wheel", Some(json!({ "lines": [0, 8], "at": at })));
    }
    let before = app.state();
    say(&flow, &mut app, 2, "two");
    super::end_turn(&flow, &mut app, "release.2");
    let top_of = |state: &Value, id: &Value| {
        (transcript_windows(state).into_iter())
            .find(|window| window["id"] == *id)
            .and_then(|window| window["scroll"]["top"].as_u64())
            .unwrap_or(0)
    };
    let after = app.wait_for("the carrier followed", |state| {
        top_of(state, &carrier) > top_of(&before, &carrier) + 50
    });
    let reader = transcript_windows(&before)
        .into_iter()
        .find(|window| window["id"] != carrier)
        .expect("the reader")["id"]
        .clone();
    assert_eq!(top_of(&after, &reader), top_of(&before, &reader));
    app.send_keys("C-c C-o");
    app.send_keys("C-x 1");
    app.send_keys("i");
    app.wait_for("the composer", in_composer);

    // Point on a queued message drops that one alone, never the one its row is now.
    say(&flow, &mut app, 3, "three");
    for queued in ["left", "gone"] {
        app.send_keys(&keys(queued));
        app.send_keys("C-c C-c");
    }
    app.send_keys("C-c C-q");
    app.send_keys("C-n");
    app.send_keys("d");
    app.send_keys("d");
    let state = app.wait_for("one queued", |state| text(state).contains("Queued (1)"));
    let shown = text(&state);
    assert!(
        shown.contains("1. left") && !shown.contains("gone"),
        "{shown}"
    );
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

/// Whether point is in the conversation.
fn in_conversation(state: &Value) -> bool {
    state["buffer"]["name"] == "*claude: proj*"
}

/// `C-v` and `M-v` in the composer scroll the conversation, and a draft taller than its window itself;
/// `C-x o` goes between the two while the session is alone, and beside a file comes to the composer
/// while it shows, whichever was used last, else to the conversation (ADR 0308).
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_composer_scrolls_its_conversation_and_c_x_o_comes_into_it() {
    let (flow, mut app) = started("native-between");
    say(&flow, &mut app, 1, "one");
    super::end_turn(&flow, &mut app, "release.1");
    shown_past(&mut app, 0);
    app.send_keys(&keys("a draft"));
    let end = top(&app.state());
    app.send_keys("M-v");
    let state = app.wait_for("the conversation back", |state| top(state) < end);
    assert!(in_composer(&state) && text(&state) == "a draft", "{state}");
    assert_eq!(state["cursor"]["offset"], 7, "{state}");
    app.send_keys("C-v");
    app.wait_for("its end again", |state| top(state) == end);
    // Point is at the draft's end already, so `M->` goes to the conversation's.
    app.send_keys("M-v M-v");
    app.wait_for("the conversation back", |state| top(state) < end);
    app.send_keys("M->");
    let state = app.wait_for("its end by M->", |state| top(state) == end);
    assert!(in_composer(&state) && text(&state) == "a draft", "{state}");

    app.send_keys("C-x o");
    app.wait_for("the conversation", in_conversation);
    app.send_keys("C-x o");
    app.wait_for("the composer", in_composer);
    // The file beside the session, and back.
    app.send_keys("C-x 3");
    app.open_file(&flow.project.join("notes.md"));
    let in_file = |state: &Value| state["buffer"]["name"] == "notes.md";
    app.wait_for("the file", in_file);
    app.send_keys("C-x o");
    app.wait_for("the composer", in_composer);
    app.send_keys("C-c C-o");
    app.wait_for("the conversation", in_conversation);
    app.send_keys("C-x o");
    app.wait_for("the file", in_file);
    app.send_keys("C-x o");
    app.wait_for("the composer, though it was not used last", in_composer);
    app.send_keys("C-g");
    app.wait_for("the conversation alone", in_conversation);
    app.send_keys("C-x o");
    app.wait_for("the file", in_file);
    app.send_keys("C-x o");
    app.wait_for("the conversation, its composer hidden", in_conversation);
    app.send_keys("a");
    app.wait_for("the composer again", in_composer);

    // Taller than its window, the draft scrolls itself, and `C-M-v`'s is the conversation still.
    for _ in 0..30 {
        app.send_keys("C-j");
    }
    let state = app.state();
    let (before, draft) = (top(&state), state["scroll"]["top"].clone());
    app.send_keys("M-v");
    let state = app.wait_for("the draft back", |state| state["scroll"]["top"] != draft);
    assert_eq!(top(&state), before, "{state}");
    app.send_keys("C-M-S-v");
    let state = app.wait_for("the conversation back", |state| top(state) < before);
    assert!(in_composer(&state), "{state}");
    let _ = app.exchange("exit", None);
}

/// Scrolled back, `C-g` and `a` move no row, new rows neither, and the mark of the rows below stays; a
/// send goes to the end, which the window follows again (ADR 0308, "Called and put away").
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_reader_is_not_moved_as_the_composer_comes_and_goes() {
    let (flow, mut app) = started("native-follow-reader");
    say(&flow, &mut app, 1, "one");
    super::end_turn(&flow, &mut app, "release.1");
    shown_past(&mut app, 0);
    say(&flow, &mut app, 2, "two");
    wheel(&mut app, 8);
    let away = top(&app.state());
    app.send_keys("C-g");
    let state = app.wait_for("the conversation alone", |state| {
        in_conversation(state) && state["composer"]["hidden"] == true
    });
    assert_eq!(state["scroll"]["top"], away, "{state}");
    // Further back, its cursor is on the last row, which the composer covers next.
    app.send_keys("M-v");
    let back = app.state()["scroll"]["top"].as_u64().unwrap_or(0);
    super::end_turn(&flow, &mut app, "release.2");
    let state = app.state();
    assert_eq!(state["scroll"]["top"], back, "a row that came moved it");
    app.send_keys("M-r M-r M-r");
    app.send_keys("a");
    let state = app.wait_for("the composer", in_composer);
    assert_eq!(top(&state), back, "{state}");
    assert!(state["composer"]["below"]["rows"].as_u64() > Some(0));

    say(&flow, &mut app, 3, "three");
    super::end_turn(&flow, &mut app, "release.3");
    let shown = shown_past(&mut app, back + 60);
    assert!(shown.contains("reply 3 line 60."), "{shown}");
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

/// The composer floats over its transcript and says what its send key does: that it sends while
/// the session is idle and queues a text while a turn runs, in its mark and in the row under its
/// text, which says nothing of it with no text (ADR 0305, as amended).
/// `C-u C-c C-o` hides it with its draft, which leaves a pill over the transcript; a click on the
/// pill brings it back, as `a` and `i` do, its draft kept, and `C-g` hides it too (ADR 0305, ADR 0308).
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_composer_says_what_its_send_key_does_and_hides_leaving_a_pill() {
    let (flow, mut app) = started("native-composer-float");
    let composer = |state: &Value| state["composer"].clone();
    let state = app.wait_for("the words of an idle session", |state| {
        composer(state)["mark"] == "›" && composer(state)["sends"] == "C-c C-c sends"
    });
    // A row of text and the row under it between its two edges, a cell in from its host's sides.
    let rect = composer(&state)["rect"].clone();
    assert_eq!(rect["rows"], 4, "{state}");
    let host = &transcript(&state)["area"];
    assert_eq!(
        rect["column"].as_u64(),
        host["column"].as_u64().map(|c| c + 1)
    );

    // While a turn runs, a send queues; with nothing written there is nothing to queue.
    say(&flow, &mut app, 1, "one");
    app.wait_for("no words with nothing written", |state| {
        composer(state)["mark"] == "⏸" && composer(state)["sends"] == ""
    });
    app.send_keys("x");
    app.wait_for("the words of a turn under way", |state| {
        composer(state)["mark"] == "⏸"
            && (composer(state)["sends"].as_str())
                .is_some_and(|said| said.starts_with("C-c C-c queues for the turn's end"))
    });
    app.send_keys("DEL");
    super::end_turn(&flow, &mut app, "release.1");
    app.wait_for("idle again", |state| composer(state)["mark"] == "›");

    // Hidden with a draft: the transcript is selected, and the pill says the draft is there. The
    // draft is short, so its words fit a pill of half a narrow window's width.
    app.send_keys(&keys("zqv"));
    app.send_keys("C-u C-c C-o");
    let state = app.wait_for("the pill", |state| {
        composer(state)["hidden"] == true && !composer(state)["pill"].is_null()
    });
    assert_eq!(state["buffer"]["name"], "*claude: proj*");
    assert!(composer(&state)["rect"].is_null(), "{state}");
    // At most half the transcript's width: as the window narrows, its words drop, then its
    // length (ADR 0308, Q6). The window's width is the display's, so any of the three may show.
    let pill = composer(&state)["pill"].clone();
    let said = pill["text"].as_str().unwrap_or_default();
    let narrowed = [
        "✎ draft · \"zqv\" · 3 chars · a",
        "✎ draft · 3 chars · a",
        "✎ draft · a",
    ];
    assert!(narrowed.contains(&said), "{said}");
    let host = (state["windows"].as_array().into_iter().flatten())
        .find(|window| window["selected"] == true)
        .and_then(|window| window["area"]["columns"].as_u64())
        .unwrap_or(0);
    assert!(
        pill["rect"]["columns"].as_u64().unwrap_or(u64::MAX) * 2 <= host,
        "{state}"
    );

    // `a` brings it back with its draft. `C-g` ends a region first and then hides it; then a click
    // on the pill brings it back.
    app.send_keys("a");
    let state = app.wait_for("the composer back", |state| {
        in_composer(state) && composer(state)["hidden"] == false
    });
    assert!(composer(&state)["pill"].is_null());
    assert!(text(&state).contains("zqv"), "{state}");
    app.send_keys("C-SPC C-b C-g");
    let state = app.state();
    assert!(
        in_composer(&state) && composer(&state)["hidden"] == false,
        "{state}"
    );
    app.send_keys("C-g");
    let state = app.wait_for("the pill again", |state| !composer(state)["pill"].is_null());
    // What the session does is said beside it, over the footer (ADR 0308).
    let row = composer(&state);
    let said = row["doing"].as_str().is_some_and(|doing| !doing.is_empty());
    assert!(said, "{state}");
    let rect = &composer(&state)["pill"]["rect"];
    let at = json!({
        "row": rect["row"],
        "column": rect["column"].as_u64().unwrap_or(0) + 2,
    });
    app.call("mouse", Some(json!({ "press": "left", "at": at })));
    app.call("mouse", Some(json!({ "release": "left", "at": at })));
    let state = app.wait_for("the composer back by a click", |state| {
        in_composer(state) && composer(state)["hidden"] == false
    });
    assert!(text(&state).contains("zqv"), "{state}");
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}
