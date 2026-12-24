//! Org's level-1 headings drawn at a scale through a running instance (ADR 0246, PR 6):
//! `get-state` gives the scaled cell's size, a heading's row as tall as it, the rows below
//! placed after it, a click on a heading finding its cell by the scaled width, the goal of
//! `C-p` landing on the cell under its pixels, the cursor's place a scaled cell, a line that
//! becomes a heading as it is typed, and a long heading wrapped at the scaled width.
//! Markdown's (PR 7): `#` and setext level-1 headings scaled outside fenced code, a fence typed
//! far below taking a heading above into code, and an underline typed scaling the line over it.
//! And a git status's sections (ADR 0354): each as tall as a scaled cell, and no other row, with
//! clicks, `C-n`, `C-p` and a region right on and beside one.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. Which lines scale,
//! how they wrap and how a goal crosses scales are in oso-core's tests, and how the renderer
//! draws them in oso-render's.

use serde_json::{Value, json};

use super::cursor;
use super::git_status::{has, project, rows_until, trusted_status};
use super::harness::{App, Scratch};
use super::row_heights::{grid, numbers};

const TEXT: &str = "#+STARTUP: showall\n* Heading one\n** Two\nbody text here\n* Three\n";

/// A level-1 heading longer than any window is wide.
fn long_heading() -> String {
    format!("* {}\n", "word ".repeat(60))
}

/// A scaled line's cell's width and height, in physical pixels.
fn scaled_cell(state: &Value) -> [f64; 2] {
    let pair = &state["grid"]["scaled"];
    [0, 1].map(|i| pair[i].as_f64().expect("a scaled cell's pixel"))
}

/// A left click on the selected window's text at pixel `y` from its text area's top and pixel
/// `x` from its left.
fn click_px(app: &mut App, y: f64, x: f64) {
    let state = app.state();
    let ([x0, y0], [width, height]) = grid(&state);
    let windows = state["windows"].as_array().expect("windows");
    let window = (windows.iter())
        .find(|window| window["selected"] == true)
        .expect("a selected window");
    let cell = |key: &str| window["area"][key].as_f64().expect("an area's cell");
    let at = json!({
        "x": x0 + cell("column") * width + x,
        "y": y0 + cell("row") * height + y,
    });
    app.call("mouse", Some(json!({ "press": "left", "at": at })));
    app.call("mouse", Some(json!({ "release": "left", "at": at })));
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_org_level_one_heading_is_drawn_at_a_scale_and_clicks_and_motion_follow_it() {
    let scratch = Scratch::new("scaled-lines");
    let text = format!("{TEXT}{}", long_heading());
    let file = scratch.write("notes.org", text.as_bytes());
    let mut app = App::start(Some(&file), scratch.path());
    app.visual_aids_off();
    app.wait_until_ready();
    let state = app.state();
    let (_, [w, h]) = grid(&state);
    let [sw, sh] = scaled_cell(&state);
    assert!(sw > w && sh > h, "a scaled cell is larger: {state}");
    let (h, sh) = (h.round() as u64, sh.round() as u64);

    // Level 1 a scaled cell tall, the rest a cell, each row where the last ends.
    let heights = numbers(&state, "heights");
    assert_eq!(heights[..5], [h, sh, h, h, sh], "{state}");
    let tops = numbers(&state, "tops");
    assert_eq!(tops[..5], [0, h, h + sh, 2 * h + sh, 3 * h + sh]);

    // A click on the heading finds its cell by the scaled width: the middle of its third.
    click_px(&mut app, (h + sh / 2) as f64, 2.5 * sw);
    assert_eq!(cursor(&app.state()), (1, 2), "the heading's third cell");

    // From column 6 of the body, `C-p C-p` lands on the heading's cell under those pixels.
    app.send_keys("C-n C-n C-a C-f C-f C-f C-f C-f C-f");
    assert_eq!(cursor(&app.state()), (3, 6));
    app.send_keys("C-p C-p");
    let under = (6.0 * w / sw).floor() as u64;
    assert_eq!(cursor(&app.state()), (1, under), "the scaled cell under x");
    app.send_keys("C-n C-n");
    assert_eq!(cursor(&app.state()), (3, 6), "the goal kept its pixels");

    // The cursor's place for the input method is the heading's scaled cell.
    app.send_keys("C-p C-p");
    let state = app.state();
    let place = &state["cursor"]["px"];
    let at = |i: usize| place[i].as_f64().expect("the cursor's place");
    assert_eq!((at(2), at(3)), (sw, sh as f64), "{state}");

    // A body line becomes a level-1 heading as "* " is typed at its start, and back.
    app.send_keys("C-n C-n C-a * SPC");
    assert_eq!(numbers(&app.state(), "heights")[3], sh, "a heading now");
    app.send_keys("DEL DEL");
    assert_eq!(numbers(&app.state(), "heights")[3], h, "a body line again");

    // Wrapped, the long heading's rows hold no more than its scaled cells, each a scaled row.
    app.send_keys("C-x x t");
    let state = app.state();
    let windows = state["windows"].as_array().expect("windows");
    let window = (windows.iter())
        .find(|window| window["selected"] == true)
        .expect("a selected window");
    let columns = window["area"]["columns"]
        .as_f64()
        .expect("the area's columns");
    let most = (columns * w / sw).floor() as usize - 1;
    let rows = state["text"]["rows"].as_array().expect("rows");
    let first = (rows.iter())
        .position(|row| row.as_str().is_some_and(|row| row.starts_with("* word")))
        .expect("the long heading's first row");
    let cells = |index: usize| {
        rows[index]
            .as_str()
            .expect("text")
            .trim_end()
            .chars()
            .count()
    };
    assert!(
        cells(first) <= most,
        "{} cells, at most {most}",
        cells(first)
    );
    assert!(cells(first + 1) > 0, "it goes on in a second row");
    let heights = numbers(&state, "heights");
    assert_eq!(heights[first..first + 2], [sh, sh], "both rows scaled");
}

/// A Markdown file: a level-1 heading, a level-2 one and a `#` comment in fenced code; a tilde
/// block that never closes, so it holds no code, with a setext heading and a line for an
/// underline in it; then more than a chunk of text, so that an edit at the end is far from the
/// headings.
fn markdown() -> String {
    let filler = (0..40).map(|n| format!("filler line of plain prose, number {n}\n"));
    let head = "# Title\n## Two\n```sh\n# comment\n```\n~~~\nOver\n===\nUnder\n\n";
    format!("{head}{}last\n", filler.collect::<String>())
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_markdown_level_one_heading_is_drawn_at_a_scale_outside_fenced_code() {
    let scratch = Scratch::new("scaled-markdown");
    let file = scratch.write("README.md", markdown().as_bytes());
    let mut app = App::start(Some(&file), scratch.path());
    app.visual_aids_off();
    app.wait_until_ready();
    let state = app.state();
    let (_, [_, h]) = grid(&state);
    let [_, sh] = scaled_cell(&state);
    let (h, sh) = (h.round() as u64, sh.round() as u64);

    // `# Title` and `Over` over `===` are level 1; `## Two`, the comment in code and the
    // underline are not.
    let first = |app: &mut App| numbers(&app.state(), "heights")[..10].to_vec();
    assert_eq!(first(&mut app), [sh, h, h, h, h, h, sh, h, h, h], "{state}");

    // A closing fence typed at the end closes the tilde block: the setext heading over a
    // kilobyte above is in code now, and out again as it goes.
    app.send_keys("M-> ~ ~ ~ M-<");
    let closed = [sh, h, h, h, h, h, h, h, h, h];
    assert_eq!(first(&mut app), closed, "in code");
    app.send_keys("M-> DEL DEL DEL M-<");
    assert_eq!(
        first(&mut app),
        [sh, h, h, h, h, h, sh, h, h, h],
        "out again"
    );

    // An underline typed under `Under` makes it a level-1 heading, and back.
    app.send_keys("C-n C-n C-n C-n C-n C-n C-n C-n C-n = =");
    assert_eq!(first(&mut app)[8], sh, "a setext heading now");
    app.send_keys("DEL DEL");
    assert_eq!(first(&mut app)[8], h, "a line again");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_git_statuss_sections_are_drawn_at_a_scale_and_clicks_and_motion_follow_them() {
    let scratch = Scratch::new("scaled-status");
    let file = project(&scratch);
    let mut app = trusted_status(&scratch, &file);
    let shown = rows_until(&mut app, |rows| has(rows, "Unstaged changes (1)  +2 -2"));
    let sections: Vec<usize> = (shown.iter().enumerate())
        .filter(|(_, row)| {
            ["Untracked files", "Unstaged changes", "Recent commits"]
                .iter()
                .any(|name| row.starts_with(name))
        })
        .map(|(index, _)| index)
        .collect();
    assert_eq!(sections.len(), 3, "{shown:?}");
    let state = app.state();
    let (_, [_, h]) = grid(&state);
    let [sw, sh] = scaled_cell(&state);
    let (h, sh) = (h.round() as u64, sh.round() as u64);
    let (tops, heights) = (numbers(&state, "tops"), numbers(&state, "heights"));
    let last = *sections.last().expect("a section");
    for row in 0..=last {
        let tall = if sections.contains(&row) { sh } else { h };
        assert_eq!(heights[row], tall, "row {row}: {state}");
        assert_eq!(tops[row + 1], tops[row] + tall, "row {row}: {state}");
    }

    // The last pixel of the row above, the section's first and last, and the first below it.
    let title = sections[1];
    let (top, end) = (tops[title], tops[title + 1]);
    for (y, row) in [
        (top - 1, title - 1),
        (top, title),
        (end - 1, title),
        (end, title + 1),
    ] {
        click_px(&mut app, y as f64 + 0.5, 0.5);
        assert_eq!(cursor(&app.state()), (row as u64, 0), "pixel {y}");
    }
    click_px(&mut app, (top + sh / 2) as f64, 3.5 * sw);
    assert_eq!(cursor(&app.state()), (title as u64, 3), "its fourth cell");

    // Down over the section and back, and a region from the row above it to the one below.
    click_px(&mut app, (top - 1) as f64 + 0.5, 0.5);
    for row in [title, title + 1, title + 2] {
        app.send_keys("C-n");
        assert_eq!(cursor(&app.state()), (row as u64, 0));
    }
    app.send_keys("C-p C-p");
    assert_eq!(cursor(&app.state()), (title as u64, 0));
    app.send_keys("C-SPC C-n");
    let state = app.state();
    assert_eq!(cursor(&state), (title as u64 + 1, 0));
    let windows = state["windows"].as_array().expect("windows");
    let window = (windows.iter())
        .find(|window| window["selected"] == true)
        .expect("a selected window");
    assert_eq!(window["mark_active"], true, "{window}");
    assert_eq!(window["selections"][0]["mark"]["row"], title, "{window}");
}
