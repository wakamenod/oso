//! Shell commands in the running app (ADR 0261): `M-!` from a dired listing runs in the
//! directory it lists, which is listed again as the command ends, and `C-g` stops a command
//! that never ends while oso keeps taking keys.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. The thread, the
//! decoding and the messages have their own tests.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::harness::{App, Scratch};
use super::typing;

/// The shown buffer's rows, whole.
fn rows(app: &mut App) -> Vec<String> {
    let text = app.call("get-text", Some(json!({ "start_row": 0, "rows": 1000 })));
    text["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

/// Waits for a row of the shown buffer to end with `name`.
fn shows_row(app: &mut App, name: &str) {
    let started = Instant::now();
    while !rows(app).iter().any(|row| row.ends_with(name)) {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "no {name} in {:?}",
            rows(app)
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn m_bang_in_a_listing_runs_there_and_lists_it_again() {
    let scratch = Scratch::new("shell-command-listing");
    let notes = scratch.write("listed/notes.md", b"agenda\n");
    let mut app = App::start(Some(&notes), scratch.path());
    app.wait_until_ready();
    app.send_keys("C-x C-j");
    app.wait_for("the listing", |state| state["buffer"]["name"] == "listed/");
    shows_row(&mut app, "notes.md");

    // `:>made.txt` makes an empty file where it runs, with no space to type.
    app.send_keys("M-!");
    app.wait_for("the prompt", |state| {
        state["prompts"]
            .as_array()
            .is_some_and(|all| !all.is_empty())
    });
    app.send_keys(&typing(":>made.txt"));
    app.send_keys("RET");
    // The listing is listed again as the command ends, not at its watch's next look.
    shows_row(&mut app, "made.txt");
    assert!(scratch.path().join("listed/made.txt").is_file());
    let state = app.wait_for("the end said", |state| {
        state["echo"] == "(Shell command succeeded with no output)"
    });
    assert_eq!(state["buffer"]["name"], "listed/", "{state}");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn c_g_stops_a_shell_command_that_never_ends() {
    let scratch = Scratch::new("shell-command-stop");
    let notes = scratch.write("notes.md", b"agenda\n");
    let mut app = App::start(Some(&notes), scratch.path());
    app.wait_until_ready();

    app.send_keys("M-!");
    app.wait_for("the prompt", |state| {
        state["prompts"]
            .as_array()
            .is_some_and(|all| !all.is_empty())
    });
    app.send_keys(&typing("sleep"));
    app.send_keys("SPC 1 0 0 0 RET");
    app.wait_for("the seconds counted", |state| {
        state["echo"].as_str().is_some_and(|echo| {
            echo.starts_with("Shell command… ") && echo.ends_with("(C-g stops it)")
        })
    });
    // oso still takes keys meanwhile.
    app.send_keys("C-e");
    app.wait_for("point at the end", |state| state["cursor"]["column"] == 6);
    app.send_keys("C-g");
    app.wait_for("the stop said", |state| {
        state["echo"] == "Shell command stopped"
    });
    // Another can run now.
    app.send_keys("M-!");
    app.wait_for("the prompt", |state| {
        state["prompts"]
            .as_array()
            .is_some_and(|all| !all.is_empty())
    });
    app.send_keys(&typing("true"));
    app.send_keys("RET");
    app.wait_for("the end said", |state| {
        state["echo"] == "(Shell command succeeded with no output)"
    });
}
