//! A float that shows a buffer in the running app (ADR 0193), on `dev-buffer-float`'s stand-in
//! buffer, of text to read: it draws over the text, `get-state` names it and reads the window
//! beneath, `q` closes it, keys move, search and copy in it, any other does nothing, and one opened
//! under a prompt waits for it to close. The dev socket's keys and commands stand in for the person's.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test: its place, its
//! keys and its hiding have their own tests.

use serde_json::{Value, json};

use super::harness::{App, Scratch};
use super::{cursor, numbered_lines};

const FLOAT: &str = "*dev-float*";

fn float(state: &Value) -> &Value {
    &state["float"]
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_buffer_float_draws_over_the_text_and_keys_close_it() {
    let scratch = Scratch::new("buffer-float");
    let file = scratch.write("lines.txt", &numbered_lines(60));
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    assert_eq!(float(&app.state()), &Value::Null);
    let before = app.screenshot();

    app.run_command("dev-buffer-float", None).unwrap();
    let state = app.state();
    assert_eq!(float(&state), &json!({ "buffer": FLOAT, "shown": true }));
    // The window beneath is what the state speaks of, and nothing of the float's text.
    assert_eq!(state["buffer"]["name"], "lines.txt");
    assert!(!state.to_string().contains("dev float line"));
    let shown = app.screenshot();
    assert!(
        shown.differs_in(&before, 0..shown.height) > 0,
        "the float changed what shows"
    );
    // More comes at its end while it shows.
    app.run_command("dev-buffer-float", None).unwrap();
    assert_eq!(float(&app.state())["shown"], true);

    app.send_keys("q");
    let state = app.state();
    assert_eq!(float(&state), &Value::Null);
    assert_eq!(cursor(&state), (0, 0), "q does nothing more");

    // Keys that read act in it, and nothing beneath moves: a search, a region and its copy.
    app.run_command("dev-buffer-float", Some(4)).unwrap();
    let resting = app.screenshot();
    app.send_keys("C-n C-s f l o a t");
    let found = app.screenshot();
    assert!(
        found.differs_in(&resting, 0..found.height) > 0,
        "the match shows in the float"
    );
    app.send_keys("RET C-SPC C-a M-w");
    let state = app.state();
    assert_eq!(float(&state)["shown"], true);
    assert_eq!(cursor(&state), (0, 0), "nothing beneath moves");
    assert_eq!(
        state["kill_ring"]["newest"]["pieces"],
        json!(["dev float"]),
        "from the match's end to its line's start"
    );
    // Any other key does nothing, and says what closes it.
    app.send_keys("C-k");
    let state = app.state();
    assert_eq!(float(&state)["shown"], true);
    assert_eq!(state["echo"], "C-k does nothing here: q closes the float");
    // A region goes before the float.
    app.send_keys("C-SPC C-n C-g");
    assert_eq!(float(&app.state())["shown"], true);
    app.send_keys("C-g");
    assert_eq!(float(&app.state()), &Value::Null);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_buffer_float_opened_under_a_prompt_waits_for_it_to_close() {
    let scratch = Scratch::new("buffer-float-prompt");
    let file = scratch.write("lines.txt", &numbered_lines(60));
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    app.send_keys("M-g g");
    // At the completion float's place, written before it shows.
    app.run_command("dev-buffer-float", Some(4)).unwrap();
    let state = app.state();
    assert_eq!(float(&state), &json!({ "buffer": FLOAT, "shown": false }));
    assert_eq!(
        state["prompts"][0]["kind"], "number",
        "the prompt keeps the keys"
    );
    app.send_keys("C-g");
    let state = app.state();
    assert_eq!(state["prompts"], json!([]));
    assert_eq!(float(&state)["shown"], true);
    app.send_keys("C-g");
    assert_eq!(float(&app.state()), &Value::Null);
}

/// The cell `(row, column)` cells down and across from the middle of the tiled window's area,
/// which a centred float covers.
fn from_the_middle(state: &Value, (row, column): (u64, u64)) -> Value {
    let area = &state["windows"][0]["area"];
    let half = |key: &str, of: &str| {
        area[key].as_u64().expect("an area's place") + area[of].as_u64().expect("its size") / 2
    };
    json!({ "row": half("row", "rows") + row, "column": half("column", "columns") + column })
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_mouse_acts_in_a_buffer_float_and_only_a_press_outside_closes_it() {
    let scratch = Scratch::new("buffer-float-mouse");
    let file = scratch.write("lines.txt", &numbered_lines(60));
    let mut app = App::start(Some(&file), scratch.path());
    app.visual_aids_off();
    app.wait_until_ready();
    app.run_command("dev-buffer-float", None).unwrap();
    let state = app.state();
    assert_eq!(float(&state)["shown"], true);

    // A click in it keeps it, and nothing beneath moves.
    let middle = from_the_middle(&state, (0, 0));
    app.call("mouse", Some(json!({ "press": "left", "at": middle })));
    app.call("mouse", Some(json!({ "release": "left", "at": middle })));
    let state = app.state();
    assert_eq!(float(&state)["shown"], true, "a click in it keeps it");
    assert_eq!(cursor(&state), (0, 0));

    // The wheel over it scrolls it, and keeps it: to its top, where its rows are its short
    // numbered lines.
    app.call("wheel", Some(json!({ "lines": [0, 100], "at": middle })));
    assert_eq!(float(&app.state())["shown"], true, "the wheel keeps it");

    // A drag in it selects its text, which `M-w` copies with it still open. The middle
    // column is past the end of its short lines: from one line's end to the next's.
    let to = from_the_middle(&state, (1, 0));
    app.call("mouse", Some(json!({ "press": "left", "at": middle })));
    app.call("mouse", Some(json!({ "move": true, "at": to })));
    app.call("mouse", Some(json!({ "release": "left", "at": to })));
    assert_eq!(float(&app.state())["shown"], true, "a drag in it keeps it");
    app.send_keys("M-w");
    let state = app.state();
    assert_eq!(float(&state)["shown"], true, "M-w is the float's");
    let pieces = state["kill_ring"]["newest"]["pieces"].clone();
    let copied = pieces[0].as_str().expect("a piece was copied");
    assert!(
        copied.starts_with("\ndev float line "),
        "the next line, whole: {pieces}"
    );

    // A press outside closes it, and then acts beneath: point goes to the cell.
    let area = &state["windows"][0]["area"];
    let corner = json!({ "row": area["row"], "column": area["column"].as_u64().unwrap() + 3 });
    app.call("mouse", Some(json!({ "press": "left", "at": corner })));
    app.call("mouse", Some(json!({ "release": "left", "at": corner })));
    let state = app.state();
    assert_eq!(float(&state), &Value::Null, "a press outside closes it");
    assert_eq!(cursor(&state), (0, 3));
}
