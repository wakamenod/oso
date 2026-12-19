//! The text's size in a running instance (ADR 0324): the zoom's keys and the configuration file
//! change the cells, a terminal's program is told its new size, and a restart keeps the size.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. The range, the
//! keys' routing and a row's height are in unit tests.

use serde_json::Value;

use super::config::{replace, with_config};
use super::handover::hand_over;
use super::harness::App;
use super::row_heights::grid;

/// The terminals' shell: no startup file of the person's runs.
const TERMINAL: &str = "[terminal]\nshell = \"/bin/sh\"\nlogin = false\n";

/// A cell's size in physical pixels.
fn cell(state: &Value) -> [f64; 2] {
    grid(state).1
}

/// The rows the terminal's grid has, once a row shows that `stty size` gave its program the same.
fn told_its_rows(state: &Value) -> Option<u64> {
    let terminal = &state["terminals"][0];
    let size = &terminal["size"];
    let told = format!("{} {}", size["rows"], size["columns"]);
    let rows = terminal["rows"].as_array()?;
    rows.iter()
        .any(|row| row == told.as_str())
        .then(|| size["rows"].as_u64())
        .flatten()
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_zoom_and_the_file_change_the_cells_and_a_terminals_size() {
    let (scratch, config) = with_config("text-size", TERMINAL.as_bytes());
    let mut app = App::start_with_config(None, scratch.path(), &config);
    let usual = cell(&app.wait_until_ready());
    app.run_command("terminal", None).expect("terminal runs");
    app.wait_for("the shell's prompt", |state| {
        state["terminals"][0]["rows"][0]
            .as_str()
            .is_some_and(|row| row.ends_with('$'))
    });
    let ask = "s t t y SPC s i z e RET";
    app.send_keys(ask);
    let before = app.wait_for("the size at the start", |state| {
        told_its_rows(state).is_some()
    });
    let before = told_its_rows(&before).expect("just waited for");

    // In a terminal the keys are oso's, and its program learns the new size.
    app.send_keys("M-= M-= M-=");
    app.wait_for("larger cells", |state| cell(state)[1] > usual[1]);
    app.send_keys(ask);
    app.wait_for("fewer rows told", |state| {
        told_its_rows(state).is_some_and(|rows| rows < before)
    });

    // A size written in the file replaces the zoom, with a line height of its own.
    replace(
        &config,
        &format!("{TERMINAL}[ui]\nfont_size = 10\nline_height = 2.0\n"),
    );
    let tall = app.wait_for("the file's size", |state| cell(state)[0] < usual[0]);
    let scale = tall["scale"].as_f64().expect("the window's scale");
    // The same on every system: no own line is this tall, a font's or the estimate's without one.
    assert_eq!(cell(&tall)[1], (20.0 * scale).round(), "twice 10 pt");

    // Without them it is today's grid again, to the pixel.
    replace(&config, TERMINAL);
    app.wait_for("the usual cells", |state| cell(state) == usual);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_restart_keeps_the_size_zoomed_to() {
    let (scratch, config) = with_config("text-size-restart", b"[ui]\nfont_size = 12\n");
    let mut old = App::start_with_config(None, scratch.path(), &config);
    old.wait_until_ready();
    let usual = cell(&old.state());
    old.send_keys("M-= M-= M-= M-=");
    let zoomed = cell(&old.wait_for("larger cells", |state| cell(state)[1] > usual[1]));

    let mut new = App::start_with_config(None, scratch.path(), &config);
    new.wait_until_ready();
    hand_over(&mut old, &mut new);
    new.wait_for("the size handed over", |state| cell(state) == zoomed);
    // The configured size is still the file's.
    new.send_keys("M-0");
    new.wait_for("the configured size", |state| cell(state) == usual);
}
