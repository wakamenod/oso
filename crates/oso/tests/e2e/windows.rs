//! Window splits in the running app (ADR 0112): `C-x 3` lays two windows side by side and
//! draws both, `C-x o` selects the other, a key goes to the selected one only and a
//! composition ends there, `C-x 0` and `C-x 1` delete windows, and a buffer that may hold
//! secrets beside the selected window keeps screenshots refused, with secure input following
//! the selected window. The wheel scrolls the window under the pointer and selects none. A
//! click on a window's text selects it and moves point to the cell (ADR 0183); on its gutter,
//! it only selects it. A drag in the gap between two cards moves their edge, by whole columns,
//! and selects neither (ADR 0298).
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. The tree, the
//! commands and what each window draws have their own tests in oso-core, the dispatcher's
//! grid snapshots and the app's panes.

use serde_json::{Value, json};

use super::harness::{App, FAKE_SECRET, Scratch, window_px};
use super::png::Png;

fn windows(state: &Value) -> &[Value] {
    state["windows"].as_array().expect("windows are listed")
}

fn columns(window: &Value) -> u64 {
    window["columns"].as_u64().expect("a window's columns")
}

/// The pixels drawn at the top of the frame's right part, where only a right window's first
/// rows of text are: clear of the cards' edges in the middle, and under the headers (ADR 0300).
///
/// From the selected window's first row of cells down and to the end of its last column, as
/// the window draws them in `state`, so the top and right of its card's edge (ADR 0298) are
/// left out.
fn drawn_at_the_top_right(shot: &Png, state: &Value) -> usize {
    let (columns, rows) = window_px(state);
    shot.drawn_in(
        shot.width * 53 / 100..columns.end,
        rows.start..shot.height / 10,
    )
}

/// The pixels drawn at the top of the frame's middle, where the edges of two halves' cards are,
/// from the selected window's first row of cells down in `state`, below the cards' top edges.
fn drawn_at_the_top_middle(shot: &Png, state: &Value) -> usize {
    let (_, rows) = window_px(state);
    shot.drawn_in(
        shot.width * 49 / 100..shot.width * 51 / 100,
        rows.start..shot.height / 10,
    )
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn c_x_3_draws_both_windows_and_a_key_goes_to_the_selected_one() {
    let scratch = Scratch::new("windows-split");
    let file = scratch.write("notes.md", b"agenda\nbudget\n");
    let mut app = App::start(Some(&file), scratch.path());
    app.visual_aids_off();
    let state = app.wait_until_ready();
    let whole = columns(&state["window"]);
    let one = app.screenshot();
    assert_eq!(drawn_at_the_top_right(&one, &state), 0, "short lines");
    assert_eq!(drawn_at_the_top_middle(&one, &state), 0, "no divider");

    app.send_keys("C-x 3");
    let state = app.state();
    let split = windows(&state);
    assert_eq!(split.len(), 2);
    assert_eq!(split[1]["selected"], true, "the new window is selected");
    // Cards, on by default, are a gap and their padding apart, which take a column or more
    // (ADR 0298, PR 3).
    assert!(
        columns(&split[0]) + columns(&split[1]) < whole,
        "the gap between the cards takes a column or more"
    );
    let two = app.screenshot();
    assert!(
        drawn_at_the_top_middle(&two, &state) > 0,
        "the cards' edges are drawn"
    );
    // Only a system with a text backend draws text (ADR 0036): when Linux gets one this fails,
    // and this line should change with it.
    assert_eq!(
        drawn_at_the_top_right(&two, &state) > 0,
        cfg!(target_os = "macos"),
        "the right window draws its text on macOS and only there"
    );

    // Back in the first window, its cursor goes down a line and types there; the new one's
    // stays.
    app.send_keys("C-x o C-n x");
    let state = app.state();
    let split = windows(&state);
    assert_eq!(split[0]["selected"], true);
    assert_eq!(state["text"]["rows"][1], "xbudget");
    assert_eq!(
        split[1]["selections"][0]["cursor"], 0,
        "the new window's cursor"
    );
    assert_eq!(split[0]["selections"][0]["cursor"], 8);

    app.send_keys("C-x 0");
    let state = app.state();
    assert_eq!(windows(&state).len(), 1);
    assert_eq!(columns(&state["window"]), whole, "it takes the frame back");

    app.send_keys("C-x 2 C-x 2 C-x 1");
    assert_eq!(windows(&app.state()).len(), 1);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_composition_ends_when_another_window_is_selected() {
    let scratch = Scratch::new("windows-ime");
    let file = scratch.write("notes.txt", b"abc\n");
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    app.send_keys("C-x 3");
    app.try_call("ime", Some(json!({ "preedit": "か" })))
        .expect("a composition");
    assert_eq!(app.state()["ime"]["composing"], true);
    app.run_command("other-window", None)
        .expect("the socket selects the other window");
    let state = app.state();
    assert_eq!(state["ime"]["composing"], false, "it ends");
    assert_eq!(windows(&state)[0]["selected"], true, "back in the first");
    assert_eq!(state["text"]["rows"][0], "abc", "nothing of it went in");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_secret_buffer_beside_keeps_screenshots_refused_and_secure_input_follows_selection() {
    let scratch = Scratch::new("windows-secret");
    let plain = scratch.write("plain.txt", b"plain text\n");
    let env = scratch.write(".env", format!("{FAKE_SECRET}\n").as_bytes());
    let mut app = App::start(Some(&plain), scratch.path());
    app.wait_until_ready();
    app.send_keys("C-x 3");
    app.open_file(&env);
    app.wait_until_ready();
    app.send_keys("C-x o");
    let state = app.state();
    assert_eq!(
        state["buffer"]["name"], "plain.txt",
        "the plain window is selected"
    );
    let refused = app
        .try_call("screenshot", None)
        .expect_err("no screenshot with a secret beside");
    assert!(refused.contains("secret"), "{refused}");
    if cfg!(target_os = "macos") {
        let wanted = |state: &Value| state["secure_input"]["wanted"] == true;
        assert!(!wanted(&state), "keys go to the plain window");
        app.send_keys("C-x o");
        app.wait_for("secure input in the secret window", wanted);
        app.send_keys("C-x o");
        app.wait_for("none back in the plain one", |state| !wanted(state));
    }
}

/// Each window's buffer name, in the tree's order.
fn shown_names(state: &Value) -> Vec<Value> {
    let buffers = state["buffers"].as_array().expect("buffers are listed");
    windows(state)
        .iter()
        .map(|window| {
            let buffer = buffers
                .iter()
                .find(|buffer| buffer["id"] == window["buffer"]);
            buffer.map_or(Value::Null, |buffer| buffer["name"].clone())
        })
        .collect()
}

fn top(window: &Value) -> u64 {
    window["scroll"]["top"]
        .as_u64()
        .expect("a window's top row")
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_split_frame_comes_back_after_a_restart_with_each_windows_buffer_and_place() {
    let scratch = Scratch::new("windows-restart");
    let notes = scratch.write("notes.md", b"agenda\nbudget\nhiring\n");
    let plan = scratch.write("plan.md", b"first\nsecond\nthird\n");
    let mut old = App::start(Some(&notes), scratch.path());
    old.wait_until_ready();
    // notes | plan, with plan split below and its lower half selected on its second line.
    old.send_keys("C-x 3");
    old.open_file(&plan);
    old.wait_until_ready();
    old.send_keys("C-x 2 C-n");
    let before = old.state();
    assert_eq!(windows(&before).len(), 3);

    let mut new = App::start(None, scratch.path());
    new.wait_until_ready();
    let (state, _) = super::handover::hand_over(&mut old, &mut new);
    assert_eq!(state["version"], 6);
    let after = new.wait_for("both files loaded", |state| {
        windows(state).len() == 3
            && state["buffers"]
                .as_array()
                .is_some_and(|buffers| buffers.iter().all(|b| b["loading"].is_null()))
    });
    assert_eq!(
        shown_names(&after),
        shown_names(&before),
        "each window's buffer"
    );
    let selected = |state: &Value| -> Vec<Value> {
        windows(state)
            .iter()
            .map(|window| window["selected"].clone())
            .collect()
    };
    assert_eq!(
        selected(&after),
        selected(&before),
        "the same window selected"
    );
    assert_eq!(
        super::handover::cursor_kept(&after),
        super::handover::cursor_kept(&before),
        "its cursor"
    );
    if after["surface"] == before["surface"] {
        let areas = |state: &Value| -> Vec<Value> {
            windows(state)
                .iter()
                .map(|window| window["area"].clone())
                .collect()
        };
        assert_eq!(areas(&after), areas(&before), "the same layout");
    }
    new.stop_and_read_log();
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_wheel_scrolls_the_window_under_the_pointer_without_selecting_it() {
    let scratch = Scratch::new("windows-wheel");
    let text: String = (0..300).map(|i| format!("line {i}\n")).collect();
    let file = scratch.write("long.txt", text.as_bytes());
    let mut app = App::start(Some(&file), scratch.path());
    app.visual_aids_off();
    app.wait_until_ready();
    app.send_keys("C-x 2");
    let state = app.state();
    let split = windows(&state);
    assert_eq!(split[1]["selected"], true, "the lower window is selected");
    let upper_rows = split[0]["rows"].as_u64().expect("a window's rows");
    // Past the upper window's header and text, and the lower one's header (ADR 0300).
    let lower_row = upper_rows + 2;

    // A notch down over the upper window scrolls it and leaves the selection alone.
    let wheel = |row: u64| json!({ "lines": [0, -1], "at": { "row": row, "column": 2 } });
    let scrolled = app.call("wheel", Some(wheel(1)));
    assert_eq!(scrolled["moved"], true);
    let state = app.state();
    let split = windows(&state);
    assert_eq!(top(&split[0]), 3, "one notch is three rows");
    assert_eq!(top(&split[1]), 0);
    assert_eq!(split[1]["selected"], true, "nothing else is selected");

    // Over the lower window, that one, by another id.
    let lower = app.call("wheel", Some(wheel(lower_row)));
    assert_ne!(lower["window"], scrolled["window"]);
    let state = app.state();
    assert_eq!((top(&windows(&state)[0]), top(&windows(&state)[1])), (3, 3));

    // In the margin, and with no place, the selected window.
    let margin = json!({ "lines": [0, -1], "at": { "x": 1.0, "y": 1.0 } });
    assert_eq!(app.call("wheel", Some(margin))["window"], lower["window"]);
    let nowhere = json!({ "lines": [0, 1] });
    assert_eq!(app.call("wheel", Some(nowhere))["window"], lower["window"]);
    let state = app.state();
    assert_eq!(top(&windows(&state)[1]), 3, "down a notch, then up one");
    assert_eq!(top(&windows(&state)[0]), 3);
}

/// The cursor of `window`'s primary selection: a byte offset, as the dev state gives it.
fn cursor(window: &Value) -> u64 {
    window["selections"][0]["cursor"]
        .as_u64()
        .expect("a selection's cursor")
}

/// A left click at `row`, `column` from the top left of `window`'s area.
fn click(app: &mut App, window: &Value, row: u64, column: u64) {
    let area = &window["area"];
    let at = json!({
        "row": area["row"].as_u64().expect("an area's row") + row,
        "column": area["column"].as_u64().expect("an area's column") + column,
    });
    app.call("mouse", Some(json!({ "press": "left", "at": at })));
    app.call("mouse", Some(json!({ "release": "left", "at": at })));
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_click_moves_point_to_its_cell_and_on_the_gutter_only_selects() {
    let scratch = Scratch::new("windows-click");
    let file = scratch.write("notes.txt", b"agenda\nbudget items\nend\n");
    let mut app = App::start(Some(&file), scratch.path());
    app.visual_aids_off();
    app.wait_until_ready();
    app.send_keys("C-x 3");
    let state = app.state();
    let split = windows(&state).to_vec();
    assert_eq!(split[1]["selected"], true, "the right window is selected");
    let (left, right) = (&split[0], &split[1]);

    // The first press on the left window selects it and moves its point to the cell; the
    // right window's stays.
    click(&mut app, left, 1, 3);
    let state = app.state();
    let now = windows(&state);
    assert_eq!(now[0]["selected"], true, "the click selected it");
    assert_eq!(
        cursor(&now[0]),
        10,
        "line 1, column 3: past `agenda` and its newline"
    );
    assert_eq!(cursor(&now[1]), 0);

    // Past a line's end, to its end.
    let past = columns(left) - 2;
    assert!(past > 6, "the window is wider than `agenda`");
    click(&mut app, left, 0, past);
    let state = app.state();
    assert_eq!(cursor(&windows(&state)[0]), 6, "the end of `agenda`");

    // With line numbers on, a press on the right window's gutter selects it and moves nothing.
    app.run_command("global-display-line-numbers-mode", Some(1))
        .expect("line numbers turn on");
    click(&mut app, right, 2, 0);
    let state = app.state();
    let now = windows(&state);
    assert_eq!(now[1]["selected"], true, "the gutter's click selected it");
    assert_eq!(cursor(&now[1]), 0);
    assert_eq!(cursor(&now[0]), 6);
}

/// A left drag from `from` to `to`, each a `(row, column)` from the top left of `window`'s
/// area, with one move between.
fn drag(app: &mut App, window: &Value, from: (u64, u64), to: (u64, u64)) {
    let area = &window["area"];
    let cell = |(row, column): (u64, u64)| {
        json!({
            "row": area["row"].as_u64().expect("an area's row") + row,
            "column": area["column"].as_u64().expect("an area's column") + column,
        })
    };
    app.call("mouse", Some(json!({ "press": "left", "at": cell(from) })));
    app.call("mouse", Some(json!({ "move": true, "at": cell(to) })));
    app.call("mouse", Some(json!({ "release": "left", "at": cell(to) })));
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_drag_selects_the_region_from_the_press_and_m_w_copies_it() {
    let scratch = Scratch::new("windows-drag");
    let file = scratch.write("notes.txt", b"agenda\nbudget items\nend\n");
    let mut app = App::start(Some(&file), scratch.path());
    app.visual_aids_off();
    app.wait_until_ready();
    let state = app.state();
    let window = windows(&state)[0].clone();

    drag(&mut app, &window, (0, 2), (1, 6));
    let state = app.state();
    let now = &windows(&state)[0];
    assert_eq!(now["mark_active"], true, "the region shows");
    assert_eq!(
        cursor(now),
        13,
        "line 1, column 6: past `agenda` and `budget`"
    );
    assert_eq!(
        now["selections"][0]["mark"]["offset"], 2,
        "the mark is where the press put point"
    );
    assert_eq!(now["selections"].as_array().map(Vec::len), Some(1));

    // Nothing is copied until `M-w`.
    assert_eq!(state["kill_ring"]["entries"], 0);
    app.send_keys("M-w");
    let state = app.state();
    assert_eq!(
        state["kill_ring"]["newest"]["pieces"],
        json!(["enda\nbudget"])
    );

    // A click without a move hides the region, as before.
    click(&mut app, &window, 2, 1);
    let state = app.state();
    assert_eq!(windows(&state)[0]["mark_active"], false);
    assert_eq!(cursor(&windows(&state)[0]), 21);
}

/// The pixel along x in the middle of the gap between the left window's cells and the right
/// one's, on row `y`: each window's cells are on a grid of its own (ADR 0298), and the state
/// gives the selected one's, so `C-x o` selects each in turn.
fn gap_between(app: &mut App) -> (f64, f64, f64) {
    let right = window_px(&app.state());
    app.send_keys("C-x o");
    let state = app.state();
    let left = window_px(&state);
    app.send_keys("C-x o");
    let cell = state["grid"]["cell"][0].as_f64().expect("a cell's width");
    let x = (f64::from(left.0.end) + f64::from(right.0.start)) / 2.0;
    let y = f64::from(left.1.start + left.1.end) / 2.0;
    (x, y, cell)
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_drag_in_the_gap_moves_the_edge_between_two_windows_and_selects_neither() {
    let scratch = Scratch::new("windows-gap-drag");
    let file = scratch.write("notes.md", b"agenda\nbudget\n");
    let mut app = App::start(Some(&file), scratch.path());
    app.visual_aids_off();
    app.wait_until_ready();
    app.send_keys("C-x 3");
    let state = app.state();
    let (left, right) = (columns(&windows(&state)[0]), columns(&windows(&state)[1]));
    let (x, y, cell) = gap_between(&mut app);

    // Three cells and a little to the right: three columns go from the right window to the
    // left one, whose edge alone moved, and the right window stays selected.
    let at = |x: f64| json!({ "x": x, "y": y });
    app.call("mouse", Some(json!({ "press": "left", "at": at(x) })));
    app.call(
        "mouse",
        Some(json!({ "move": true, "at": at(x + 3.3 * cell) })),
    );
    app.call(
        "mouse",
        Some(json!({ "release": "left", "at": at(x + 3.3 * cell) })),
    );
    let state = app.state();
    let split = windows(&state);
    assert_eq!(
        (columns(&split[0]), columns(&split[1])),
        (left + 3, right - 3)
    );
    assert_eq!(
        split[1]["selected"], true,
        "a drag in the gap selects no window"
    );

    // And back past where it started: the left window gives two.
    let (x, y, cell) = gap_between(&mut app);
    let at = |x: f64| json!({ "x": x, "y": y });
    app.call("mouse", Some(json!({ "press": "left", "at": at(x) })));
    app.call(
        "mouse",
        Some(json!({ "move": true, "at": at(x - 5.0 * cell) })),
    );
    app.call(
        "mouse",
        Some(json!({ "release": "left", "at": at(x - 5.0 * cell) })),
    );
    let split = windows(&app.state()).to_vec();
    assert_eq!(
        (columns(&split[0]), columns(&split[1])),
        (left - 2, right + 2)
    );
}
