//! Several pictures of a native session's transcript as a grid (ADR 0325), with the fake
//! `claude -p`: a tool's result brings three synthetic PNGs, which show under one label line as
//! tiles of one block. `C-f` and `C-b` on the label go from one to the next, its name on the
//! label and a line around its tile, and on from the last; a press on a tile opens it in the
//! viewer, as `RET` does, which turns to the others, up to the first and the last, and opens one
//! in a window. Once the turn ends and folds, the grid stays under its line. Where
//! the helper reads no pictures, the label stands alone and keeps its keys as any line's.
//!
//! Must not depend on: the app's internals, or what the unit tests cover: where the tiles go,
//! the rows `C-n` goes by, counts and groups.

use serde_json::{Value, json};

use super::super::super::harness::{App, window_px};
use super::super::super::png::{PICTURE_LEVELS, Png, near};
use super::pictures::{FOLD, after, base64, blocks, folding_fake, png, started};
use super::{Flow, MESSAGE, text, untimed};

/// The pictures' size, and the colour of each.
const SIZE: (u32, u32) = (90, 60);
const COLOURS: [[u8; 3]; 3] = [[200, 40, 40], [40, 160, 60], [50, 70, 210]];

/// The id of the call that brings them.
const CALL: &str = "toolu_e2egrid";

/// What the fake prints: the person's message replayed, then a tool's call and its result, the
/// pictures. The turn stays open, its rows in sight.
fn stream() -> String {
    let images: Vec<Value> = (COLOURS.iter())
        .map(|colour| {
            json!({"type": "image", "source": {
                "type": "base64", "media_type": "image/png", "data": base64(&png(SIZE, *colour))
            }})
        })
        .collect();
    let lines = [
        json!({"type": "system", "subtype": "init", "cwd": "/w", "session_id": "s", "model": "m"}),
        json!({"type": "user", "isReplay": true, "uuid": "u-1", "message": {"content": MESSAGE}}),
        json!({"type": "assistant", "message": {"id": "m1", "content": [
            {"type": "tool_use", "id": CALL, "name": "mcp__shots__take", "input": {}},
        ]}}),
        json!({"type": "user", "message": {"content": [
            {"type": "tool_result", "tool_use_id": CALL, "content": images},
        ]}}),
    ];
    let lines: Vec<String> = lines.iter().map(Value::to_string).collect();
    format!("{}\n", lines.join("\n"))
}

/// What the label says with picture `n` at point.
fn label(n: usize) -> String {
    format!("3 images · {CALL}-{n}.png · ")
}

/// The left, top, right and bottom of `shot`'s pixels of `colour`.
fn bounds(shot: &Png, colour: [u8; 3]) -> Option<[usize; 4]> {
    (shot.rgba.chunks_exact(4).enumerate())
        .filter(|(_, pixel)| near(pixel, colour, PICTURE_LEVELS))
        .map(|(at, _)| (at % shot.width as usize, at / shot.width as usize))
        .fold(None, |found, (x, y)| {
            let [left, top, right, bottom] = found.unwrap_or([x, y, x, y]);
            Some([left.min(x), top.min(y), right.max(x), bottom.max(y)])
        })
}

/// A screenshot once each picture's pixels show in it, and where each does.
fn all_drawn(app: &mut App) -> (Png, [[usize; 4]; 3]) {
    for _ in 0..100 {
        let shot = app.screenshot();
        if let [Some(a), Some(b), Some(c)] = COLOURS.map(|colour| bounds(&shot, colour)) {
            return (shot, [a, b, c]);
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    panic!("the pictures never showed");
}

/// The pixel of `shot` in the middle of the line around a tile at point, left of its picture at
/// `place`.
fn mark([left, top, _, bottom]: [usize; 4], shot: &Png, scale: f64) -> [u8; 3] {
    let beside = if scale > 1.5 { 4 } else { 2 };
    let at = (top + bottom) / 2 * shot.width as usize + left - beside;
    shot.rgba[at * 4..at * 4 + 3].try_into().unwrap()
}

/// `C-f` and `C-b` on the label, the line around the tile with them, and a press on the third.
fn keys_and_a_press_go_among_the_tiles(app: &mut App, line: usize) {
    let state = app.wait_for("the grid's block", |state| blocks(state).len() == 1);
    let scale = state["scale"].as_f64().expect("the window's scale");
    let (shot, places) = all_drawn(app);
    let [first, second, _] = places;
    assert!(first[2] < second[0], "side by side: {places:?}");
    let marks = |shot: &Png| [first, second].map(|place| mark(place, shot, scale));
    let none = marks(&shot);

    app.send_keys("M-<");
    app.run_command("next-line", Some(i64::try_from(line).unwrap()))
        .unwrap();
    app.send_keys("C-f");
    app.wait_for("the second's name", |state| text(state).contains(&label(1)));
    let on_second = marks(&app.screenshot());
    assert_eq!(on_second[0], none[0], "no line around the first");
    assert_ne!(on_second[1], none[1], "a line around the second");
    app.send_keys("C-b");
    app.wait_for("the first's name", |state| text(state).contains(&label(0)));
    let on_first = marks(&app.screenshot());
    assert_eq!(
        on_first,
        [on_second[1], none[1]],
        "and then around the first"
    );

    // Past the last, on from the label line's end, as on any line.
    app.run_command("forward-char", Some(3)).unwrap();
    let state = app.wait_for("the third's name", |state| text(state).contains(&label(2)));
    assert_eq!(state["cursor"]["row"], json!(line + 1), "{state}");

    the_viewer_turns_and_opens_a_window(app, first);
}

/// Waits for the viewer to show picture `n`, its pixels too.
fn viewed(app: &mut App, n: usize) {
    let file = format!("{CALL}-{n}.png");
    let state = app.wait_for("the picture in the viewer", |state| {
        state["float"] == json!({ "buffer": file.as_str(), "shown": true })
    });
    // Its float, and the picture in it, are in the middle of the session's window.
    let (across, down) = window_px(&state);
    let (x, y) = ((across.start + across.end) / 2, (down.start + down.end) / 2);
    for _ in 0..100 {
        let shot = app.screenshot();
        let middle = y as usize * shot.width as usize + x as usize;
        if near(
            &shot.rgba[middle * 4..middle * 4 + 4],
            COLOURS[n],
            PICTURE_LEVELS,
        ) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    panic!("picture {n} never showed in the viewer");
}

/// The names of the call's kept files that buffers show.
fn kept(state: &Value) -> Vec<String> {
    let mut names: Vec<String> = (state["buffers"].as_array().into_iter().flatten())
        .filter_map(|buffer| buffer["name"].as_str())
        .filter(|name| name.starts_with(CALL))
        .map(str::to_owned)
        .collect();
    names.sort();
    names
}

/// A press on the viewer's left side: its float is as wide as the room or 52 columns, centred.
fn press_side(app: &mut App) {
    let state = app.state();
    let (across, down) = window_px(&state);
    let cell = state["grid"]["cell"][0].as_f64().expect("a cell's width");
    let width = f64::from(across.end - across.start);
    let columns = ((width / cell).floor() - 6.0).min(52.0);
    let middle = f64::from(across.start) + width / 2.0;
    let at = json!({
        "x": middle - (columns / 2.0 - 0.5) * cell,
        "y": (down.start + down.end) / 2,
    });
    app.call("mouse", Some(json!({ "press": "left", "at": at })));
    app.call("mouse", Some(json!({ "release": "left", "at": at })));
}

/// A press on the tile at `first` opens the viewer, which `n`, `p` and a press on its side turn;
/// `q` closes it with the last one shown at point, and `RET` opens it in a window.
fn the_viewer_turns_and_opens_a_window(app: &mut App, first: [usize; 4]) {
    let at = json!({"x": (first[0] + first[2]) / 2, "y": (first[1] + first[3]) / 2});
    app.call("mouse", Some(json!({ "press": "left", "at": at })));
    app.call("mouse", Some(json!({ "release": "left", "at": at })));
    viewed(app, 0);
    assert_eq!(kept(&app.state()), [format!("{CALL}-0.png")]);

    app.send_keys("p");
    app.wait_for("the first is the first", |state| {
        state["echo"].as_str() == Some("No previous picture")
    });
    app.send_keys("n");
    viewed(app, 1);
    app.send_keys("n");
    viewed(app, 2);
    let state = app.state();
    assert_eq!(
        kept(&state),
        [format!("{CALL}-2.png")],
        "one buffer at a time"
    );
    app.send_keys("n");
    app.wait_for("the last is the last", |state| {
        state["echo"].as_str() == Some("No next picture")
    });

    press_side(app);
    viewed(app, 1);
    app.send_keys("q");
    let state = app.wait_for("no viewer", |state| state["float"].is_null());
    assert!(
        text(&state).contains(&label(1)),
        "the last shown is at point"
    );
    assert_eq!(kept(&state), Vec::<String>::new(), "and no buffer is left");

    app.send_keys("RET");
    viewed(app, 1);
    app.send_keys("C-c C-c");
    app.wait_for("no text in the viewer", |state| {
        state["echo"].as_str() == Some("Open the picture in a window first (RET)")
    });
    app.send_keys("RET");
    let opened = format!("{CALL}-1.png");
    app.wait_for("the picture in a window", |state| {
        state["float"].is_null()
            && state["buffer"]["name"] == opened.as_str()
            && (state["buffers"].as_array().into_iter().flatten())
                .any(|buffer| buffer["name"] == opened.as_str() && buffer["kind"] == "image")
    });
    app.send_keys("C-x o");
    app.wait_for("the session again", |state| {
        state["buffer"]["name"] == "*claude: proj*"
    });
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn several_pictures_show_as_tiles_under_one_label_and_keys_and_a_press_go_among_them() {
    let flow = Flow::with("native-picture-grid", &folding_fake(), &stream());
    let mut app = started(&flow);
    let state = app.wait_for("the label", |state| {
        state["buffer"]["name"] == "*claude: proj*" && text(state).contains(&label(0))
    });
    let shown = text(&state);
    assert_eq!(shown.matches(&format!("{CALL}-")).count(), 1, "{shown}");
    let line = (shown.lines())
        .position(|line| line.starts_with("    3 images · "))
        .unwrap();
    if crate::images::PICTURES {
        keys_and_a_press_go_among_the_tiles(&mut app, line);
    }

    flow.scratch.write("after.jsonl", after().as_bytes());
    flow.scratch.write(FOLD, b"");
    let folded = format!("▸ Worked 1.0 s · 1 tool (take 1)\n  {}", label(0));
    let state = app.wait_for("the folded turn", |state| {
        let shown = text(state);
        shown.contains("Here it is.") && shown.contains("▸ Worked")
    });
    assert!(untimed(&text(&state)).contains(&folded), "{state}");
    if crate::images::PICTURES {
        app.wait_for("the folded turn's block", |state| blocks(state).len() == 1);
    }

    flow.scratch.write("go", b"0");
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}
