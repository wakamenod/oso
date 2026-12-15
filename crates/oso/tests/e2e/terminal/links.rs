//! A program's OSC 8 links (ADR 0120, "OSC 52 writes and links, as amended"): `C-c RET` in a
//! terminal enters copy mode on the newest link on the screen and shows where it leads, and
//! `C-c RET` there opens it. A `file:` link on this machine opens its file in the next window
//! and a missing one is said; an `ftp` link and a hidden `http` one are copied, and the echo
//! area says why. With Command held, the pointer over a link shows it, and a click opens one
//! shown, else shows it first. No flow opens a browser. The flow runs under `/bin/sh`, with the person's
//! leave for the agent channel to read the terminal, without which what the echo area says of a
//! link stays out of the control socket's state too.
//!
//! Must not depend on: the app's internals; which address opens has unit tests
//! (`opener::address`), as do the underline and where a copy's point goes.

use serde_json::{Value, json};

use super::super::harness::App;
use super::{open_terminal, start, type_line};

const COPY: &str = "*terminal* (copy)";

/// `text` linked to `url`, as `printf` in `sh` writes it.
fn link(url: &str, text: &str) -> String {
    format!(r"\033]8;;{url}\033\\{text}\033]8;;\033\\\n")
}

fn echo(state: &Value) -> &str {
    state["echo"].as_str().unwrap_or_default()
}

fn newest_kill(state: &Value) -> Value {
    state["kill_ring"]["newest"]["pieces"].clone()
}

/// The frame cell of column `column` of the terminal's screen row whose text is `wanted`, in
/// the selected window, whose text is the area's right part, as wide as the PTY.
fn cell_of(state: &Value, wanted: &str, column: u64) -> Value {
    let window = (state["windows"].as_array())
        .and_then(|windows| windows.iter().find(|w| w["selected"] == true))
        .expect("a selected window");
    let area = &window["area"];
    let width = super::terminal(state)["size"]["columns"]
        .as_u64()
        .unwrap_or(0);
    let left = area["column"].as_u64().unwrap_or(0)
        + area["columns"].as_u64().unwrap_or(0).saturating_sub(width);
    let row = (super::rows(state).iter().position(|row| row == wanted))
        .unwrap_or_else(|| panic!("no row {wanted:?}"));
    json!({ "row": area["row"].as_u64().unwrap_or(0) + row as u64, "column": left + column })
}

/// Presses and releases the left button at `at` with Command held.
fn command_click(app: &mut App, at: &Value) {
    app.call(
        "mouse",
        Some(json!({ "press": "left", "at": at, "command": true })),
    );
    app.call(
        "mouse",
        Some(json!({ "release": "left", "at": at, "command": true })),
    );
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn c_c_ret_shows_a_link_opens_a_file_and_copies_what_it_does_not_open() {
    let (scratch, mut app) = start("terminal-links");
    let doc = scratch.write("doc.txt", b"the linked file\n");
    let gone = scratch.path().join("gone.txt");
    let lines = [
        link("http://127.0.0.1:9/x", "web"),
        link("ftp://files.example/a", "files"),
        link(&format!("file://localhost{}", gone.display()), "gone"),
        link(&format!("file://localhost{}", doc.display()), "doc"),
    ];
    let script = format!("printf '{}'\n", lines.concat());
    let script = scratch.write("links.sh", script.as_bytes());
    open_terminal(&mut app);
    app.run_command("terminal-allow-agent-read", None).unwrap();
    type_line(&mut app, &format!("sh {}", script.display()));
    app.wait_for("the links", |state| {
        super::rows(state).iter().any(|row| row == "doc")
    });

    // From the terminal: copy mode on the newest link, where it leads shown.
    app.send_keys("C-c RET");
    let state = app.wait_for("the copy on the newest link", |state| {
        state["buffer"]["name"] == COPY && echo(state).starts_with("Link to file://localhost/")
    });
    assert!(echo(&state).ends_with("doc.txt"), "{}", echo(&state));

    // In the copy: it opens in the next window.
    app.send_keys("C-c RET");
    let state = app.wait_for("the linked file", |state| {
        state["buffer"]["name"] == "doc.txt" && state["buffer"]["loading"].is_null()
    });
    assert!(echo(&state).starts_with("Opened "), "{}", echo(&state));

    // A file that is not there is said, never made.
    app.send_keys("C-x o C-p");
    app.wait_for("point on the missing file's link", |state| {
        state["buffer"]["name"] == COPY && echo(state).ends_with("gone.txt")
    });
    app.send_keys("C-c RET");
    app.wait_for("the missing file said", |state| {
        echo(state).starts_with("No such file, so not opened: ")
    });
    assert!(!gone.exists());

    // Another scheme, and a hidden `http` target: copied, and the echo area says why.
    app.send_keys("C-p");
    app.wait_for("point on the ftp link", |state| {
        echo(state) == "Link to ftp://files.example/a"
    });
    app.send_keys("C-c RET");
    let state = app.wait_for("the ftp link copied", |state| {
        echo(state) == "Not opened, not a plain https address; copied ftp://files.example/a"
    });
    assert_eq!(newest_kill(&state), json!(["ftp://files.example/a"]));
    app.send_keys("C-p");
    app.wait_for("point on the http link", |state| {
        echo(state) == "Link to http://127.0.0.1:9/x"
    });
    app.send_keys("C-c RET");
    let state = app.wait_for("the http link copied", |state| {
        echo(state) == "A link's hidden http target is not opened; copied http://127.0.0.1:9/x"
    });
    assert_eq!(newest_kill(&state), json!(["http://127.0.0.1:9/x"]));

    // Back in the terminal: Command and the pointer over a link show it, and a click opens it.
    app.send_keys("q");
    let state = app.wait_for("the terminal again", |state| {
        state["buffer"]["name"] == "*terminal*"
    });
    let files = cell_of(&state, "files", 1);
    let web = cell_of(&state, "web", 1);
    app.call(
        "mouse",
        Some(json!({ "move": true, "at": files, "command": true })),
    );
    app.wait_for("the hovered link", |state| {
        echo(state) == "Link to ftp://files.example/a"
    });
    app.call("mouse", Some(json!({ "move": true, "at": web })));
    command_click(&mut app, &web);
    app.wait_for("the clicked link shown first", |state| {
        echo(state) == "Link to http://127.0.0.1:9/x"
    });
    command_click(&mut app, &web);
    let state = app.wait_for("the shown link opened", |state| {
        echo(state) == "A link's hidden http target is not opened; copied http://127.0.0.1:9/x"
    });
    assert_eq!(
        state["buffer"]["name"], "*terminal*",
        "no copy mode, no drag"
    );
}
