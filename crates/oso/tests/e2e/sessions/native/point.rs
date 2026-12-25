//! Point and a native session's call (ADR 0182, "Point"; ADR 0315), with the cards' fake asking
//! about an edit taller than the window and a command: point goes to no line by itself, from the
//! empty composer, a draft or the transcript, whatever the input source; what is typed there is
//! text; `C-c C-j` goes to the line, and an answer leads back; and a tall block shows its head.
//!
//! Must not depend on: the app's internals. The input source is the dev socket's, never the
//! keyboard's.

use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

use super::super::super::harness::App;
use super::super::super::worktrees::keys;
use super::request::Keyboard::{self, Japanese, Plain};
use super::request::{allow, answer, answers, asking, asks, go, keyboard, read_on, until};
use super::{Flow, in_composer, text};

/// Longer than point once waited before it went by itself.
pub(super) const LONG: Duration = Duration::from_millis(1500);

/// The person chose `source`.
pub(super) fn source(app: &mut App, source: Keyboard) {
    let japanese = source == Japanese;
    app.try_call("input-source", Some(json!({ "japanese": japanese })))
        .unwrap();
}

/// The slots docked in a window that shows the session, as drawn.
pub(super) fn slots(state: &Value) -> Vec<String> {
    (state["windows"].as_array().into_iter().flatten())
        .filter(|window| window["area"]["rows"].as_u64().unwrap_or(0) > 0)
        .filter_map(|window| window["docked"]["slot"].as_str().map(str::to_owned))
        .collect()
}

/// What the request's line says.
fn line(state: &Value) -> &str {
    state["request"]["line"].as_str().unwrap_or_default()
}

/// The cells of the window docked in `slot`.
fn place<'a>(state: &'a Value, slot: &str) -> &'a Value {
    (state["windows"].as_array().into_iter().flatten())
        .find(|window| window["docked"]["slot"] == slot)
        .map_or(&Value::Null, |window| &window["area"])
}

/// The session's flow, point in its empty composer, oso's window in front for a while.
fn in_empty_composer(name: &str) -> (Flow, App) {
    let (flow, mut app) = asking(name);
    keyboard(&mut app, Plain);
    app.send_keys("i");
    app.wait_for("the composer", in_composer);
    thread::sleep(LONG);
    (flow, app)
}

/// The request is docked, and point stayed in the composer, which holds `draft`.
pub(super) fn stays(app: &mut App, what: &str, draft: &str) {
    app.wait_for(what, |state| slots(state).contains(&"request".to_owned()));
    thread::sleep(LONG);
    let state = app.state();
    assert!(in_composer(&state), "{what}: {state}");
    assert_eq!(text(&state), draft, "{what}: {state}");
}

pub(super) fn end(flow: &Flow, mut app: App) {
    flow.scratch.write("go", b"0");
    let _ = app.exchange("exit", None);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn point_stays_in_the_empty_composer_whatever_the_source_and_the_person_goes_to_the_line() {
    let (flow, mut app) = in_empty_composer("native-point");
    let before = app.state();
    let (alone, footer) = (&before["composer"]["rect"], &before["footer"]);
    assert!(alone.is_object(), "it floats: {before}");
    assert!(footer.is_string(), "its row says the model: {before}");
    asks(&flow, &mut app, "ask", Plain);
    stays(&mut app, "a plain source", "");
    assert_eq!(slots(&app.state()), ["request", "composer"]);
    // A source told of meanwhile moves nothing.
    source(&mut app, Japanese);
    source(&mut app, Plain);
    stays(&mut app, "another source", "");
    // A letter is text in the composer, and answers nothing.
    app.send_keys("y");
    stays(&mut app, "the letter kept", "y");
    app.send_keys("DEL");
    stays(&mut app, "the letter gone", "");

    // `C-c C-j` goes to the line, right above the composer's float, which stays as it was, its own row
    // too (ADR 0353). The line says the keys that answer where point is, the composer's chords
    // (ADR 0308), then the line's.
    let state = app.state();
    assert_eq!(
        &state["composer"]["rect"], alone,
        "the float is as it was: {state}"
    );
    assert_eq!(&state["footer"], footer, "{state}");
    assert!(line(&state).contains(" C-c y "), "{state}");
    go(&mut app);
    let state = app.state();
    assert_eq!(slots(&state), ["request", "composer"], "{state}");
    assert!(!line(&state).contains("C-c "), "{state}");
    let (float, its) = (&state["composer"]["rect"], place(&state, "request"));
    assert_eq!(
        its["row"].as_u64().unwrap() + its["rows"].as_u64().unwrap(),
        float["row"].as_u64().unwrap(),
        "the line's last row is the one above the float: {state}"
    );
    assert_eq!(float, alone, "with point on the line too: {state}");
    assert_eq!(&state["footer"], footer, "{state}");
    read_on(&mut app);
    allow(&mut app);
    let state = app.wait_for("the composer, empty", in_composer);
    assert_eq!(
        (text(&state).as_str(), slots(&state)),
        ("", vec!["composer".to_owned()])
    );

    // The next request, right after: point stays, and an impatient `y` is text.
    asks(&flow, &mut app, "ask2", Plain);
    stays(&mut app, "the next request", "");
    app.send_keys("y");
    stays(&mut app, "the second y kept", "y");
    app.send_keys("DEL");
    go(&mut app);
    allow(&mut app);
    assert_eq!(answers(&flow).len(), 2);
    end(&flow, app);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_draft_stays_where_it_is_and_an_answer_leads_back_to_it() {
    let (flow, mut app) = in_empty_composer("native-point-draft");
    app.send_keys(&keys("wait, y"));
    asks(&flow, &mut app, "ask", Plain);
    stays(&mut app, "a draft", "wait, y");
    assert_eq!(slots(&app.state()), ["request", "composer"]);
    // Over a draft the line is under it, and an answer leads back to it.
    go(&mut app);
    assert_eq!(slots(&app.state()), ["request", "composer"]);
    until(&mut app, "some of it read", |state| {
        state["request"]["may_ask"] == true
    });
    answer(&mut app, "n");
    let state = app.wait_for("the draft", in_composer);
    assert_eq!(text(&state), "wait, y", "{state}");
    asks(&flow, &mut app, "ask2", Plain);
    stays(&mut app, "the next, over the draft", "wait, y");
    // Cleared, point stays still.
    app.send_keys("C-a C-k");
    stays(&mut app, "the draft cleared", "");
    go(&mut app);
    // It leaves for the transcript and stays there.
    app.send_keys("C-g");
    let state = app.wait_for("the transcript", |state| {
        state["buffer"]["name"] == "*claude: proj*"
    });
    assert_eq!(slots(&state), ["request", "composer"], "{state}");
    thread::sleep(LONG);
    assert_eq!(app.state()["buffer"]["name"], "*claude: proj*");
    // Gone, withdrawn by the CLI.
    flow.scratch.write("cancel", b"req-3");
    let state = app.wait_for("the request gone", |state| slots(state) == ["composer"]);
    assert_eq!(state["buffer"]["name"], "*claude: proj*", "{state}");
    end(&flow, app);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_block_taller_than_its_window_shows_its_head_and_then_the_end_again() {
    let (flow, mut app) = asking("native-point-head");
    keyboard(&mut app, Plain);
    thread::sleep(LONG);
    let shown = |state: &Value| text(state);
    asks(&flow, &mut app, "ask", Plain);
    // From the transcript's end, where the window follows.
    app.wait_for("the line", |state| {
        slots(state).contains(&"request".to_owned())
    });
    let state = app.state();
    assert_eq!(state["buffer"]["name"], "*claude: proj*", "{state}");
    assert!(
        shown(&state).starts_with("⚠ Edit asks to change a file"),
        "{state}"
    );
    assert!(!shown(&state).contains("+ new line 79"), "{state}");
    go(&mut app);
    read_on(&mut app);
    allow(&mut app);
    app.wait_for("the composer", in_composer);
    app.send_keys("C-c C-o");
    let state = app.wait_for("the transcript", |state| {
        state["buffer"]["name"] == "*claude: proj*"
    });
    assert!(!shown(&state).contains("asks to"), "{state}");
    assert!(shown(&state).contains("Bash"), "{state}");
    end(&flow, app);
}
