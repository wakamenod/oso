//! A directory listing's icons in the running app (ADR 0355): drawn before each name over blanks, which
//! copying, a search, a click, marks, editing names and an agent's read meet as blanks, and gone
//! with their blanks once `[ui] marks` is `"text"`.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. Which icon a row has,
//! and which rows' a window keeps, have their own tests.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::agent::let_in;
use super::config::{replace, with_config};
use super::harness::App;
use super::row_heights::{click, grid, numbers};
use super::typing;

/// Waits until `right` holds of the shown buffer's rows, and returns them.
fn rows_until(app: &mut App, what: &str, right: impl Fn(&[String]) -> bool) -> Vec<String> {
    let started = Instant::now();
    loop {
        let text = app.call("get-text", Some(json!({ "start_row": 0, "rows": 100 })));
        let rows: Vec<String> = (text["rows"].as_array().expect("rows").iter())
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
        if right(&rows) {
            return rows;
        }
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "{what}: {rows:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The row that ends in `end`.
fn row_of(rows: &[String], end: &str) -> usize {
    (rows.iter().position(|row| row.ends_with(end))).unwrap_or_else(|| panic!("{end}: {rows:?}"))
}

/// Waits until the clipboard holds `text`.
fn copied(app: &mut App, text: &str) {
    let started = Instant::now();
    loop {
        let clipboard = app.call("clipboard", None);
        if clipboard["text"] == text {
            return;
        }
        let late = started.elapsed() > Duration::from_secs(10);
        assert!(!late, "{text:?}: {clipboard}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Whether anything is drawn in the cells `columns` of the row at `row`, whose top is in view.
fn drawn(app: &mut App, row: usize, columns: std::ops::Range<usize>) -> bool {
    let state = app.state();
    let ([x0, y0], [width, height]) = grid(&state);
    let area = &state["windows"][0]["area"];
    let cell = |key: &str| area[key].as_f64().expect("an area's cell");
    let (left, top) = (x0 + cell("column") * width, y0 + cell("row") * height);
    let (tops, picture) = (numbers(&state, "tops"), app.screenshot());
    let x = |column: usize| (left + column as f64 * width).round() as u32;
    let y = |row: usize| (top + tops[row] as f64).round() as u32;
    let cells = x(columns.start) + 1..x(columns.end) - 1;
    (picture.foreground_in(cells, y(row) + 1..y(row + 1) - 1)).is_some()
}

/// Renames `rain.rs`, on the row `rain`, to `rain.rsx` with `C-x C-q`: the blanks before the name take
/// no typing, and the name does.
fn rename_rain(app: &mut App, rain: usize) {
    app.send_keys("M-< C-s");
    app.send_keys(&typing("rain"));
    app.send_keys("RET C-x C-q");
    app.wait_for("the editing", |state| {
        (state["modeline"].as_str()).is_some_and(|modeline| modeline.contains("Editable Dired"))
    });
    app.send_keys("C-a C-a C-f C-f C-f x");
    app.wait_for("the refusal", |state| {
        (state["echo"].as_str()).is_some_and(|echo| echo.contains("Text is read-only"))
    });
    app.send_keys("C-e");
    app.send_keys(&typing("x"));
    rows_until(app, "the name typed", |rows| rows[rain] == "     rain.rsx");
    assert!(drawn(app, rain, 2..4), "the icon of a name being edited");
    app.send_keys("C-c C-c");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn icons_are_drawn_over_blanks_that_copying_search_clicks_edits_and_agents_meet_as_blanks() {
    let (scratch, config) = with_config("dired-icons", b"");
    let notes = scratch.write("listed/notes.md", b"agenda\n");
    scratch.write("listed/rain.rs", b"rain\n");
    scratch.write("listed/sub/inner.md", b"inner\n");
    let mut app = App::start_with_config(Some(&notes), scratch.path(), &config);
    app.wait_until_ready();
    app.send_keys("C-x C-j");
    let shown = rows_until(&mut app, "the listing", |rows| {
        rows.iter().any(|row| row.ends_with("rain.rs"))
    });
    let row = &shown[row_of(&shown, "rain.rs")];
    assert!(row.ends_with("     rain.rs"), "past the details: {row:?}");
    // Details hidden, so that each row is its mark, the icon's blanks and the name.
    app.send_keys("(");
    let shown = rows_until(&mut app, "the details hidden", |rows| {
        rows.iter().any(|row| row == "     rain.rs")
    });
    for row in ["     .", "     ..", "     sub", "     notes.md"] {
        assert!(shown.iter().any(|shown| shown == row), "{row}: {shown:?}");
    }
    let (sub, rain) = (row_of(&shown, "sub"), row_of(&shown, "rain.rs"));
    // Point is on the header, so that the cursor is in no cell looked at.
    app.send_keys("M-<");
    for row in [sub, rain] {
        assert!(drawn(&mut app, row, 2..4), "the icon of row {row}");
        assert!(!drawn(&mut app, row, 4..5), "the blank past it");
    }

    // A click on an icon puts point on its row, where `w` copies the name alone.
    let state = app.state();
    let tops = numbers(&state, "tops");
    click(&mut app, (tops[rain] + tops[rain + 1]) / 2, 3);
    let state = app.state();
    assert_eq!(state["cursor"]["row"], rain, "{state}");
    assert_eq!(state["cursor"]["column"], 3, "{state}");
    app.send_keys("w");
    copied(&mut app, "rain.rs");
    // Copying the row gives its blanks. The first `C-a` goes to its name.
    app.send_keys("C-a C-a C-SPC C-e M-w");
    copied(&mut app, "     rain.rs");

    // A search finds a name past the blanks.
    app.send_keys("M-< C-s");
    app.send_keys(&typing("rain"));
    app.send_keys("RET");
    let state = app.wait_for("the name found", |state| state["cursor"]["row"] == rain);
    assert_eq!(state["cursor"]["column"], 9, "{state}");

    // `m` marks the row in its first column, and the icon stays.
    app.send_keys("m");
    rows_until(&mut app, "the mark", |rows| rows[rain] == "*    rain.rs");
    assert!(drawn(&mut app, rain, 2..4), "a marked row's icon");
    app.send_keys("U");
    rows_until(&mut app, "no mark", |rows| rows[rain] == "     rain.rs");

    // An agent reads blanks.
    let mut agent = let_in(&mut app);
    let read = agent.call("state", None).unwrap();
    let read: Vec<&str> = (read["text"]["rows"].as_array().expect("rows").iter())
        .filter_map(Value::as_str)
        .collect();
    assert!(read.contains(&"     rain.rs"), "{read:?}");
    drop(agent);

    rename_rain(&mut app, rain);
    let renamed = scratch.path().join("listed/rain.rsx");
    let started = Instant::now();
    while !renamed.exists() {
        assert!(started.elapsed() < Duration::from_secs(10), "renamed");
        std::thread::sleep(Duration::from_millis(20));
    }

    // Marks as text: no icon, and no room for one; and back.
    replace(&config, "[ui]\nmarks = \"text\"\n");
    let shown = rows_until(&mut app, "no blanks", |rows| {
        rows.iter().any(|row| row == "  rain.rsx")
    });
    assert_eq!(shown[sub], "  sub");
    replace(&config, "");
    rows_until(&mut app, "the blanks again", |rows| {
        rows.iter().any(|row| row == "     rain.rsx")
    });
    app.send_keys("M-<");
    assert!(drawn(&mut app, sub, 2..4), "the icon again");
}
