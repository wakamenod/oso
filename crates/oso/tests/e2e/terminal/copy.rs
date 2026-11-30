//! Copy mode (ADR 0203), as the author's ghostel: `C-c C-t` freezes the screen and scrollback
//! into `*terminal* (copy)`, shown in the terminal's place, where search, the region and `M-w`
//! work; the program's output goes on meanwhile and shows once `q` goes back; a typed key goes
//! back and reaches the program; and the agent channel reads the copy only while the person
//! lets it read the terminal.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test: the read, the
//! join of soft-wrapped rows and the keys have their own tests.

use std::time::Duration;

use serde_json::{Value, json};

use super::super::agent::let_in;
use super::{open_terminal, start, type_line, wait_for_row};

const COPY: &str = "*terminal* (copy)";

fn name(state: &Value) -> &str {
    state["buffer"]["name"].as_str().unwrap_or_default()
}

/// The rows the selected window shows, as text.
fn shown(state: &Value) -> Vec<String> {
    state["text"]["rows"]
        .as_array()
        .map(|rows| {
            rows.iter()
                .filter_map(|row| row.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// `C-c C-t`, and the copy shown.
fn enter(app: &mut super::App) -> Value {
    app.send_keys("C-c C-t");
    app.wait_for("the copy", |state| name(state) == COPY)
}

/// The terminal shown again.
fn back(app: &mut super::App) -> Value {
    app.wait_for("the terminal again", |state| name(state) == "*terminal*")
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn copy_mode_freezes_the_terminal_copies_and_goes_back() {
    let (_scratch, mut app) = start("terminal-copy");
    open_terminal(&mut app);
    type_line(&mut app, "seq 1 40");
    wait_for_row(&mut app, "40");

    let state = enter(&mut app);
    let modeline = state["modeline"].as_str().unwrap_or_default();
    assert!(modeline.contains("Copy"), "{modeline}");
    assert!(
        shown(&state).iter().any(|row| row == "40"),
        "{:?}",
        shown(&state)
    );
    // Every text command works: a search from the top, the region and `M-w`, which goes back.
    app.send_keys("M-< C-s 2 5 RET C-a C-SPC C-e");
    app.send_keys("M-w");
    let state = back(&mut app);
    assert_eq!(state["kill_ring"]["newest"]["pieces"], json!(["25"]));
    // Nothing of the copy stays.
    let buffers = state["buffers"].to_string();
    assert!(!buffers.contains(COPY), "{buffers}");

    // The program's output goes on while the copy shows, and shows once `q` goes back.
    type_line(&mut app, "sleep 2; echo later");
    enter(&mut app);
    std::thread::sleep(Duration::from_secs(3));
    let state = app.state();
    assert_eq!(name(&state), COPY);
    assert!(
        !shown(&state).iter().any(|row| row == "later"),
        "the copy stays as it was"
    );
    app.send_keys("q");
    back(&mut app);
    wait_for_row(&mut app, "later");

    // A typed key goes back and reaches the program, and the next go there too.
    enter(&mut app);
    app.send_keys("e");
    back(&mut app);
    app.send_keys("c h o SPC t y p e d RET");
    wait_for_row(&mut app, "typed");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_agent_reads_a_copy_only_while_it_may_read_the_terminal() {
    let (_scratch, mut app) = start("terminal-copy-agent");
    open_terminal(&mut app);
    type_line(&mut app, "echo copied-for-the-agent");
    wait_for_row(&mut app, "copied-for-the-agent");
    let mut agent = let_in(&mut app);
    let region = || Some(json!({ "region": true }));
    let select = |app: &mut super::App| {
        app.send_keys("M-< C-s c o p i e d RET C-a C-SPC C-e");
    };

    // Not let read: the copy is withheld too.
    enter(&mut app);
    select(&mut app);
    let refused = agent.call("text", region()).unwrap_err();
    assert!(refused.contains("only the person"), "{refused}");
    app.send_keys("q");
    back(&mut app);

    // Let read: the copy is read.
    app.run_command("terminal-allow-agent-read", None).unwrap();
    enter(&mut app);
    select(&mut app);
    let read = agent.call("text", region()).unwrap();
    assert!(read.to_string().contains("copied-for-the-agent"), "{read}");

    // The leave taken back while the copy shows: the copy follows.
    app.send_keys("C-x 2 C-x o C-x b");
    type_line(&mut app, "*terminal*");
    app.wait_for("the terminal beside the copy", |state| {
        name(state) == "*terminal*"
    });
    app.run_command("terminal-deny-agent-read", None).unwrap();
    app.send_keys("C-x o");
    app.wait_for("the copy selected", |state| name(state) == COPY);
    let refused = agent.call("text", region()).unwrap_err();
    assert!(refused.contains("only the person"), "{refused}");
}
