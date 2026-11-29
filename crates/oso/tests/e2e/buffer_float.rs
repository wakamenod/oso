//! A float that shows a buffer in the running app (ADR 0193), on `dev-buffer-float`'s stand-in
//! buffer: it draws over the text, `get-state` names it and reads the window beneath, `q` closes
//! it, any other key closes it and acts beneath, and one opened under a prompt waits for it to
//! close. The dev socket's keys and commands stand in for the person's.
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

    // Any other key closes it and does what it does in the window beneath.
    app.run_command("dev-buffer-float", None).unwrap();
    app.send_keys("C-n");
    let state = app.state();
    assert_eq!(float(&state), &Value::Null);
    assert_eq!(cursor(&state), (1, 0));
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
