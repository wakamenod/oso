//! `oso FILE` typed in a terminal (ADR 0394, step 2a): the running oso opens the files beside the
//! terminal and the command returns at once; the same words outside a terminal of oso's start an
//! oso.
//!
//! Must not depend on: the app's internals. Who may ask is tested with real programs in
//! `channel::edit`'s tests, and when a file takes the keyboard in `app::terminals::edit`'s.
//!
//! - Should the handing over fail, the command starts an oso. So that it shows nothing and reads
//!   nothing of the person's, each is run with a home and a state of the flow's own, and on macOS
//!   with no window.

use std::path::Path;

use serde_json::Value;

use super::super::harness::{App, Scratch, oso_program};
use super::{open_terminal, rows, start, type_line, wait_for_row};

/// A script that runs `oso` with `args` and says its status.
fn script(scratch: &Scratch, name: &str, args: &str) -> String {
    let (oso, home) = (oso_program(), scratch.path().display().to_string());
    let text = format!(
        "export HOME='{home}' XDG_CONFIG_HOME='{home}' OSO_STATE_DIR='{home}/other' \
         OSO_DEV_NO_WINDOW=1\n'{}' {args}\necho status $?\n",
        oso.display()
    );
    scratch.write(name, text.as_bytes()).display().to_string()
}

fn window_names(state: &Value) -> Vec<String> {
    let names = |id: &Value| {
        let buffers = state["buffers"].as_array().expect("buffers");
        let buffer = buffers.iter().find(|buffer| buffer["id"] == *id);
        buffer.and_then(|buffer| buffer["name"].as_str().map(str::to_owned))
    };
    let windows = state["windows"].as_array().expect("windows");
    (windows.iter())
        .filter_map(|window| names(&window["buffer"]))
        .collect()
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn oso_file_in_a_terminal_opens_beside_it_in_the_running_oso() {
    let (scratch, mut app) = start("terminal-oso-file");
    scratch.write("one.txt", b"a\nbcd\ne\n");
    scratch.write("two.txt", b"f\n");
    let script = script(&scratch, "open.sh", "one.txt:2:3 two.txt");
    open_terminal(&mut app);
    type_line(&mut app, &format!("cd {}", scratch.path().display()));
    type_line(&mut app, &format!("sh {script}"));
    let state = app.wait_for("the file and its place", |state| {
        let cursor = &state["cursor"];
        state["buffer"]["name"] == "one.txt" && cursor["row"] == 1 && cursor["column"] == 2
    });
    assert_eq!(window_names(&state).len(), 2, "the terminal stays: {state}");
    wait_for_row(&mut app, "status 0");
    let state = app.state();
    let buffers = state["buffers"].as_array().expect("buffers");
    assert!(buffers.iter().any(|buffer| buffer["name"] == "two.txt"));
    assert!(!scratch.path().join("other").exists(), "no oso was started");

    // Open already, it is shown again at the new place.
    app.send_keys("C-x o");
    app.wait_for("the terminal", |state| {
        state["buffer"]["name"] == "*terminal*"
    });
    let again = self::script(&scratch, "again.sh", "one.txt:3");
    type_line(&mut app, &format!("sh {again}"));
    let state = app.wait_for("the second place", |state| {
        state["buffer"]["name"] == "one.txt" && state["cursor"]["row"] == 2
    });
    let named = |name: &str| {
        let buffers = state["buffers"].as_array().expect("buffers");
        buffers
            .iter()
            .filter(|buffer| buffer["name"] == *name)
            .count()
    };
    assert_eq!(named("one.txt"), 1);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_person_who_went_elsewhere_keeps_the_keyboard_and_is_told() {
    let (scratch, mut app) = start("terminal-oso-file-away");
    scratch.write("one.txt", b"a\n");
    let script = script(&scratch, "open.sh", "one.txt");
    let text = format!("read line\ncd {}\n. {script}\n", scratch.path().display());
    let waits = scratch.write("waits.sh", text.as_bytes());
    open_terminal(&mut app);
    type_line(&mut app, &format!("sh {}", waits.display()));
    // The line it waits for, and at once away.
    app.send_keys("RET C-x b * s c r a t c h * RET");
    // What the echo area says of it is kept from agents, and so from this state.
    let state = app.wait_for("the file, unseen", |state| {
        let buffers = state["buffers"].as_array().expect("buffers");
        buffers.iter().any(|buffer| buffer["name"] == "one.txt")
    });
    assert_eq!(state["buffer"]["name"], "*scratch*");
    assert!(!window_names(&state).iter().any(|name| name == "one.txt"));
    app.send_keys("C-h e");
    let state = app.wait_for("the messages", |state| {
        state["buffer"]["name"] == "*Messages*"
    });
    let said = state["text"].to_string();
    assert!(!said.contains("one.txt"), "its path stays out: {said}");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_same_words_outside_a_terminal_of_osos_start_an_oso() {
    let (scratch, mut app) = start("terminal-oso-file-outside");
    scratch.write("one.txt", b"a\n");
    open_terminal(&mut app);
    let home = scratch.path().join("home");
    std::fs::create_dir(&home).expect("a home");
    let named = scratch.path().join("one.txt");
    let mut other = App::start_as_typed(&[Path::new(&named)], &home);
    let state = other.wait_until_ready();
    assert_eq!(state["buffer"]["name"], "one.txt");
    let state = app.state();
    assert_eq!(state["buffer"]["name"], "*terminal*");
    assert!(!rows(&state).is_empty());
    let buffers = state["buffers"].as_array().expect("buffers");
    assert!(!buffers.iter().any(|buffer| buffer["name"] == "one.txt"));
}
