//! `windmove` past a native session, which is one window to it (ADR 0308, "The session as one window,
//! as amended"): with the session above a file, up comes into its composer, or into its transcript while
//! the composer is hidden, and down leaves either for the file.
//! `windmove-swap-states-*` (ADR 0235) trade the file's and the session's places, from the file, the
//! transcript or the composer, which goes with its transcript.
//!
//! Must not depend on: the app's internals. Driven by its control socket and the fake alone;
//! where each dock goes and the strip's rows have their own unit tests.

use serde_json::Value;

use super::super::super::harness::App;
use super::super::super::spaces::trust_restricted;
use super::super::super::worktrees::keys;
use super::{Flow, in_composer};

/// The buffers of the windows in the selected window's column, the docked ones apart, top to
/// bottom: the sessions' side window has a column of its own.
fn column(state: &Value) -> Vec<Value> {
    column_with(state, |window| window["selected"] == true)
}

/// As [`column`], of the window that shows the buffer `shown`.
fn column_of(state: &Value, shown: &Value) -> Vec<Value> {
    column_with(state, |window| window["buffer"] == *shown)
}

fn column_with(state: &Value, wanted: impl Fn(&Value) -> bool) -> Vec<Value> {
    let windows = state["windows"].as_array().map_or(&[][..], Vec::as_slice);
    let at = |window: &Value, key: &str| window["area"][key].as_u64().unwrap_or(0);
    let Some(selected) = windows.iter().find(|window| wanted(window)) else {
        return Vec::new();
    };
    let mut shown: Vec<&Value> = (windows.iter())
        .filter(|window| {
            window["docked"].is_null() && at(window, "column") == at(selected, "column")
        })
        .collect();
    shown.sort_by_key(|window| at(window, "row"));
    shown
        .iter()
        .map(|window| window["buffer"].clone())
        .collect()
}

/// The transcript's buffer: the one the composer is docked under.
fn transcript(state: &Value) -> Option<Value> {
    (state["windows"].as_array().into_iter().flatten())
        .find(|window| window["docked"]["slot"] == "composer")
        .map(|composer| composer["docked"]["host"].clone())
}

/// Whether the selected window is the tree's one showing `name`, not a dock.
fn on(state: &Value, name: &str) -> bool {
    state["buffer"]["name"] == name && !in_composer(state)
}

/// The app of `flow` with a session's transcript above `notes.md`, which is selected.
fn session_above_the_file(flow: &Flow) -> App {
    let mut app = flow.start();
    app.open_file(&flow.project.join("notes.md"));
    trust_restricted(&mut app, "proj");
    app.wait_for("the project trusted", |state| {
        state["modeline"]
            .as_str()
            .is_some_and(|modeline| !modeline.contains("restricted"))
    });
    app.run_command("claude", None).unwrap();
    app.wait_for("the composer", in_composer);

    // The transcript above, the file below, which is selected.
    app.send_keys("C-x 2");
    app.wait_for("the split", |state| column(state).len() == 2);
    app.send_keys("C-x b");
    app.send_keys(&keys("notes.md"));
    app.send_keys("RET");
    let state = app.wait_for("the file below", |state| {
        let file = state["buffer"]["id"].clone();
        state["buffer"]["name"] == "notes.md"
            && transcript(state).is_some_and(|session| column(state) == [session, file])
    });
    assert!(!in_composer(&state), "{state}");
    app
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn windmove_takes_a_session_and_its_composer_as_one_window() {
    let flow = Flow::new("native-windmove");
    let mut app = session_above_the_file(&flow);

    // Up into the composer, which shows, and past the transcript there is nothing.
    app.run_command("windmove-up", None).unwrap();
    app.wait_for("the composer", in_composer);
    assert!(
        app.run_command("windmove-up", None).is_err(),
        "nothing above the session"
    );
    assert!(in_composer(&app.state()));
    app.run_command("windmove-down", None).unwrap();
    app.wait_for("the file under the session", |state| on(state, "notes.md"));
    assert!(
        app.run_command("windmove-down", None).is_err(),
        "nothing under the file"
    );
    // From the transcript, down goes past the composer; hidden, up comes into the transcript.
    app.run_command("windmove-up", None).unwrap();
    app.wait_for("the composer again", in_composer);
    app.send_keys("C-c C-o");
    app.wait_for("the transcript", |state| on(state, "*claude: proj*"));
    app.run_command("windmove-down", None).unwrap();
    app.wait_for("the file again", |state| on(state, "notes.md"));
    app.run_command("windmove-up", None).unwrap();
    app.wait_for("the composer to hide", in_composer);
    app.send_keys("C-g");
    app.wait_for("it hidden", |state| on(state, "*claude: proj*"));
    app.run_command("windmove-down", None).unwrap();
    app.wait_for("the file once more", |state| on(state, "notes.md"));
    app.run_command("windmove-up", None).unwrap();
    app.wait_for("the transcript alone", |state| on(state, "*claude: proj*"));
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn closing_the_other_window_comes_into_the_composer_only_if_it_shows() {
    let flow = Flow::new("native-close-into");
    let mut app = session_above_the_file(&flow);

    // The file's window goes.
    let state = app.state();
    let file = state["buffer"]["id"].clone();
    let session = transcript(&state).expect("the session");
    app.send_keys("C-x 0");
    app.wait_for("the composer after C-x 0", |state| {
        in_composer(state)
            && (state["windows"].as_array().into_iter().flatten()).all(|window| {
                window["buffer"] != file
                    && (window["docked"].is_null() || window["docked"]["host"] == session)
            })
    });
    // `*Help*`, shown from the conversation: `q` deletes its window.
    app.send_keys("C-c C-o");
    app.wait_for("the transcript", |state| on(state, "*claude: proj*"));
    app.send_keys("C-h k C-f");
    app.wait_for("*Help*", |state| on(state, "*Help*"));
    app.send_keys("q");
    app.wait_for("the composer after q", in_composer);
    // Hidden, the conversation has the keys.
    app.send_keys("C-g");
    app.wait_for("it hidden", |state| on(state, "*claude: proj*"));
    app.send_keys("C-h k C-f");
    app.wait_for("*Help* again", |state| on(state, "*Help*"));
    app.send_keys("q");
    app.wait_for("the transcript alone", |state| on(state, "*claude: proj*"));
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn windmove_swap_states_trade_places_with_a_transcript_its_composer_going_along() {
    let flow = Flow::new("native-windmove-swap");
    let mut app = session_above_the_file(&flow);

    // The file goes up, the transcript and its composer down, and the file stays selected.
    app.run_command("windmove-swap-states-up", None).unwrap();
    let state = app.wait_for("the file above the session", |state| {
        let file = state["buffer"]["id"].clone();
        on(state, "notes.md")
            && transcript(state).is_some_and(|session| column(state) == [file, session])
    });
    let windows = state["windows"].as_array().unwrap();
    let row = |found: &Value| found["area"]["row"].as_u64().unwrap_or(0);
    let host = (windows.iter())
        .find(|window| Some(window["buffer"].clone()) == transcript(&state))
        .unwrap();
    let composer = (windows.iter())
        .find(|window| window["docked"]["slot"] == "composer")
        .unwrap();
    assert!(row(composer) > row(host), "under its transcript: {state}");
    assert!(
        app.run_command("windmove-swap-states-up", None).is_err(),
        "nothing above the file"
    );

    // Back down; then the whole session goes, from the transcript and from its composer.
    app.run_command("windmove-swap-states-down", None).unwrap();
    app.wait_for("the file below again", |state| {
        let file = state["buffer"]["id"].clone();
        on(state, "notes.md")
            && transcript(state).is_some_and(|session| column(state) == [session, file])
    });
    let file = app.state()["buffer"]["id"].clone();
    let order = |state: &Value| -> Vec<bool> {
        let placed = column_of(state, &file);
        placed.iter().map(|buffer| *buffer == file).collect()
    };
    app.run_command("windmove-up", None).unwrap();
    app.wait_for("the composer", in_composer);
    app.run_command("windmove-swap-states-down", None).unwrap();
    app.wait_for("the session below, point in its composer", |state| {
        in_composer(state) && order(state) == [true, false]
    });
    app.send_keys("C-c C-o");
    app.wait_for("the transcript", |state| on(state, "*claude: proj*"));
    app.run_command("windmove-swap-states-up", None).unwrap();
    app.wait_for("the session above, point in its transcript", |state| {
        on(state, "*claude: proj*") && order(state) == [false, true]
    });
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}
