//! A program's clipboard writes (OSC 52; ADR 0120, Q8 as amended): one parsed within 2 s of
//! the person's key in that terminal goes to the kill ring and the clipboard, one without
//! goes to the kill ring alone, and the program's next such write takes its place while it is
//! still the newest kill, so writes again and again push out none of the person's kills. The
//! echo area names the terminal and the length. Each flow runs under `/bin/sh`.
//!
//! Must not depend on: the app's internals; the 2 s rule, the ring's replacement and the
//! policy have unit tests.

use serde_json::{Value, json};

use super::{open_terminal, start, type_line};

/// OSC 52 writes of `hello`, and of `two` and `three` after 3 s with no key.
const SCRIPT: &str = "printf '\\033]52;c;aGVsbG8=\\007'\n";
const LATE: &str =
    "sleep 3\nprintf '\\033]52;c;dHdv\\007'\nsleep 1\nprintf '\\033]52;c;dGhyZWU=\\007'\n";

fn echo(state: &Value) -> &str {
    state["echo"].as_str().unwrap_or_default()
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_programs_write_reaches_the_clipboard_only_right_after_a_key() {
    let (scratch, mut app) = start("terminal-clipboard");
    let now = scratch.write("now.sh", SCRIPT.as_bytes());
    let late = scratch.write("late.sh", LATE.as_bytes());
    open_terminal(&mut app);

    // `RET` runs it: the write comes right after the person's key.
    type_line(&mut app, &format!("sh {}", now.display()));
    let state = app.wait_for("the first write", |state| {
        echo(state) == "Copied 5 bytes from *terminal* to the kill ring and the clipboard"
    });
    assert_eq!(state["kill_ring"]["newest"]["pieces"], json!(["hello"]));
    let entries = state["kill_ring"]["entries"].as_u64().unwrap_or_default();

    // 3 s after the last key: the kill ring alone, and the second write takes the first's
    // place.
    type_line(&mut app, &format!("sh {}", late.display()));
    let state = app.wait_for("the late writes", |state| {
        state["kill_ring"]["newest"]["pieces"] == json!(["three"])
    });
    assert_eq!(
        echo(&state),
        "Copied 5 bytes from *terminal* to the kill ring only: no key there in 2 s"
    );
    assert_eq!(
        state["kill_ring"]["entries"].as_u64(),
        Some(entries + 1),
        "`two` and `three` hold one entry"
    );
}
