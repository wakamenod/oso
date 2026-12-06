//! Pictures through a running instance (ADR 0231, steps 4a and 4b): a picture's file opens in
//! image-mode, read-only, and on macOS, the one OS with the view helper so far, the window draws
//! it at one of its pixels to one of the screen's, from the text area's top left; image-mode's
//! keys turn, flip and zoom it; `n` and `p` visit the directory's other pictures in place of its
//! buffer, and `C-c C-c` shows its file as text and back.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. Which file takes
//! which mode, how a picture is fitted, and the helper's decoding are in unit tests.

use std::time::{Duration, Instant};

use serde_json::Value;

use super::harness::{App, Scratch};
use super::png::Png;

/// The picture's size, in pixels.
const SIZE: (u32, u32) = (64, 48);

/// Its one colour, sRGB.
const RED: [u8; 3] = [255, 0, 0];

/// The keys' flow's picture's right half, sRGB.
const BLUE: [u8; 3] = [0, 0, 255];

/// A BMP of `width` × `height` pixels, all `colour`.
fn bmp(size: (u32, u32), colour: [u8; 3]) -> Vec<u8> {
    bmp_of(size, |_, _| colour)
}

/// A BMP of `width` × `height` pixels, each the colour `colour` gives at its column and row
/// from the top left: 24 bits a pixel, rows bottom to top, each padded to four bytes,
/// uncompressed. Made here, so the flow reads no file but its own.
fn bmp_of((width, height): (u32, u32), colour: impl Fn(u32, u32) -> [u8; 3]) -> Vec<u8> {
    const HEADERS: u32 = 14 + 40;
    let row = (width * 3).div_ceil(4) * 4;
    let pixels = row * height;
    let mut out = Vec::new();
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(HEADERS + pixels).to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&HEADERS.to_le_bytes());
    out.extend_from_slice(&40_u32.to_le_bytes());
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&height.to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes());
    out.extend_from_slice(&24_u16.to_le_bytes());
    out.extend_from_slice(&0_u32.to_le_bytes());
    out.extend_from_slice(&pixels.to_le_bytes());
    out.extend_from_slice(&[0; 16]);
    for line in (0..height).rev() {
        let start = out.len();
        for column in 0..width {
            let [red, green, blue] = colour(column, line);
            out.extend_from_slice(&[blue, green, red]);
        }
        out.resize(start + row as usize, 0);
    }
    out
}

/// How many of the screenshot's pixels are `colour`, within a few levels.
fn count(shot: &Png, colour: [u8; 3]) -> usize {
    shot.rgba
        .chunks_exact(4)
        .filter(|pixel| (0..3).all(|at| pixel[at].abs_diff(colour[at]) <= 8))
        .count()
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_picture_opens_read_only_and_is_drawn_at_its_own_size() {
    let scratch = Scratch::new("images");
    let file = scratch.write("red.bmp", &bmp(SIZE, RED));
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    app.wait_for("image-mode", |state| {
        state["buffer"]["read_only"] == "image"
    });
    if !cfg!(target_os = "macos") {
        return;
    }
    let whole = (SIZE.0 * SIZE.1) as usize;
    // Its edges may fall between pixels and be filtered; its inside is the colour itself.
    let inside = ((SIZE.0 - 2) * (SIZE.1 - 2)) as usize;
    let started = Instant::now();
    let drawn = loop {
        let drawn = count(&app.screenshot(), RED);
        if drawn >= inside || started.elapsed() > Duration::from_secs(10) {
            break drawn;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    assert!(
        (inside..=whole + 2 * (SIZE.0 + SIZE.1) as usize).contains(&drawn),
        "the picture is drawn once, at its own size: {drawn} red pixels for {whole}"
    );
}

/// The middle of the screenshot's pixels that are `colour`, and how many there are.
fn middle(shot: &Png, colour: [u8; 3]) -> (f64, f64, usize) {
    let (mut x, mut y, mut n) = (0.0, 0.0, 0);
    for (at, pixel) in shot.rgba.chunks_exact(4).enumerate() {
        if (0..3).all(|channel| pixel[channel].abs_diff(colour[channel]) <= 8) {
            let at = at as u32;
            x += f64::from(at % shot.width);
            y += f64::from(at / shot.width);
            n += 1;
        }
    }
    let n_f = n.max(1) as f64;
    (x / n_f, y / n_f, n)
}

/// How the picture's buffer shows, as `state` gives it: its `image.shown`.
fn shown(state: &Value) -> Option<&Value> {
    let buffers = state["buffers"].as_array()?;
    let picture = buffers.iter().find(|buffer| buffer["kind"] == "image")?;
    Some(&picture["image"]["shown"]).filter(|shown| !shown.is_null())
}

/// Waits until the screenshot's red and blue halves, each `half` pixels or near it, stand as
/// `placed` says of their middles, red's first. Off macOS there is no picture to look at.
fn wait_for_halves(
    app: &mut App,
    what: &str,
    half: usize,
    placed: impl Fn((f64, f64), (f64, f64)) -> bool,
) {
    if !cfg!(target_os = "macos") {
        return;
    }
    let started = Instant::now();
    loop {
        let shot = app.screenshot();
        let (red, blue) = (middle(&shot, RED), middle(&shot, BLUE));
        let whole = |n: usize| n * 10 >= half * 9 && n <= half * 11 / 10;
        if whole(red.2) && whole(blue.2) && placed((red.0, red.1), (blue.0, blue.1)) {
            return;
        }
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "{what}: red {red:?}, blue {blue:?}, each of about {half} pixels"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn image_mode_s_keys_turn_flip_and_zoom_the_picture() {
    let scratch = Scratch::new("image-keys");
    // Red on the left, blue on the right.
    let halves = bmp_of((64, 32), |column, _| if column < 32 { RED } else { BLUE });
    let file = scratch.write("halves.bmp", &halves);
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    app.wait_for("the picture at its own size", |state| {
        shown(state).is_some_and(|shown| shown["width"] == 64 && shown["height"] == 32)
    });
    let half = 32 * 32;
    wait_for_halves(&mut app, "upright", half, |red, blue| {
        red.0 < blue.0 && (red.1 - blue.1).abs() < 2.0
    });

    // A quarter turn clockwise brings the left half to the top.
    app.send_keys("i r");
    app.wait_for("a quarter turn", |state| {
        shown(state).is_some_and(|shown| {
            shown["rotation"] == 90 && shown["width"] == 32 && shown["height"] == 64
        })
    });
    wait_for_halves(&mut app, "turned", half, |red, blue| {
        red.1 < blue.1 && (red.0 - blue.0).abs() < 2.0
    });

    // Back as it first showed, then flipped: blue on the left.
    app.send_keys("s 0 i h");
    app.wait_for("upright and flipped", |state| {
        shown(state).is_some_and(|shown| {
            shown["rotation"] == 0 && shown["flipped"] == true && shown["width"] == 64
        })
    });
    wait_for_halves(&mut app, "flipped", half, |red, blue| {
        blue.0 < red.0 && (red.1 - blue.1).abs() < 2.0
    });

    // 20% larger: 76.8 × 38.4 rounds to 77 × 38.
    app.send_keys("i +");
    app.wait_for("20% larger", |state| {
        shown(state).is_some_and(|shown| shown["width"] == 77 && shown["height"] == 38)
    });
}

/// The names of the buffers `state` lists.
fn buffer_names(state: &Value) -> Vec<String> {
    let buffers = state["buffers"].as_array().cloned().unwrap_or_default();
    buffers
        .iter()
        .filter_map(|buffer| buffer["name"].as_str().map(str::to_owned))
        .collect()
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn n_and_p_visit_the_directory_s_pictures_and_c_c_c_c_shows_the_text() {
    let scratch = Scratch::new("image-files");
    for name in ["a.bmp", "b.bmp", "c.bmp"] {
        scratch.write(name, &bmp((8, 8), RED));
    }
    scratch.write("note.txt", b"not a picture\n");
    let mut app = App::start(Some(&scratch.path().join("a.bmp")), scratch.path());
    app.wait_until_ready();
    app.wait_for("a.bmp in image-mode", |state| {
        state["buffer"]["name"] == "a.bmp" && state["buffer"]["read_only"] == "image"
    });

    // Each picture in turn, in place of the one before; note.txt is passed over.
    for name in ["b.bmp", "c.bmp"] {
        app.send_keys("n");
        app.wait_for(name, |state| {
            state["buffer"]["name"] == name && state["buffer"]["read_only"] == "image"
        });
    }
    let state = app.state();
    let names = buffer_names(&state);
    assert!(
        !names.iter().any(|name| name == "a.bmp" || name == "b.bmp"),
        "the pictures before were killed: {names:?}"
    );
    app.send_keys("n");
    app.wait_for("the end", |state| {
        state["echo"] == "No next file in this directory" && state["buffer"]["name"] == "c.bmp"
    });
    app.send_keys("p");
    app.wait_for("back to b.bmp", |state| state["buffer"]["name"] == "b.bmp");

    // Its file as text, binary as a BMP's is, and back.
    app.send_keys("C-c C-c");
    app.wait_for("the text", |state| {
        state["buffer"]["name"] == "b.bmp" && state["buffer"]["read_only"] == "binary"
    });
    app.send_keys("C-c C-c");
    app.wait_for("the picture again", |state| {
        state["buffer"]["read_only"] == "image"
    });
}

/// A photo-like picture, 1600 × 1000: a sky that lightens to the horizon, a sun, a dark
/// mountain and ground that darkens to the bottom, with a green square at the top left and a
/// yellow one at the top right, so that a turn or a flip shows which way it went.
fn landscape(column: u32, row: u32) -> [u8; 3] {
    const HORIZON: u32 = 600;
    let corner = !(80..1520).contains(&column);
    if row < 80 && corner {
        return if column < 80 {
            [0, 200, 0]
        } else {
            [240, 220, 0]
        };
    }
    let (dx, dy) = (i64::from(column) - 1200, i64::from(row) - 250);
    if dx * dx + dy * dy < 120 * 120 {
        return [250, 150, 40];
    }
    // A mountain whose peak stands at column 500, row 250.
    let peak = 250 + column.abs_diff(500) * 7 / 10;
    if row >= peak && row < HORIZON {
        return [70, 60, 80];
    }
    let shade = |from: u32, to: u32, at: u32, span: u32| {
        let (from, to) = (i64::from(from), i64::from(to));
        u8::try_from(from + (to - from) * i64::from(at) / i64::from(span)).unwrap_or(0)
    };
    if row < HORIZON {
        [
            shade(40, 200, row, HORIZON),
            shade(90, 220, row, HORIZON),
            250,
        ]
    } else {
        let below = row - HORIZON;
        [
            shade(90, 40, below, 400),
            shade(140, 70, below, 400),
            shade(50, 20, below, 400),
        ]
    }
}

/// Writes the photo-like picture an app check of image-mode's keys opens to the path
/// `OSO_CHECK_PICTURE` names, as a BMP. It opens no window: run it with `--ignored --exact`.
/// Without the variable, as in `just e2e`, it writes nothing.
#[test]
#[ignore = "writes the app check's picture where OSO_CHECK_PICTURE says"]
fn write_the_check_picture() {
    let Some(path) = std::env::var_os("OSO_CHECK_PICTURE") else {
        return;
    };
    std::fs::write(path, bmp_of((1600, 1000), landscape)).unwrap();
}

#[test]
fn the_flow_s_picture_is_the_size_it_says() {
    let bytes = bmp((3, 2), RED);
    // Two rows of three pixels, each padded from 9 bytes to 12.
    assert_eq!(bytes.len(), 54 + 24);
    assert_eq!(&bytes[54..57], &[0, 0, 255]);
    assert_eq!(&bytes[63..66], &[0, 0, 0]);
    // The bottom row comes first: a picture whose top row is blue ends with it.
    let top_blue = bmp_of((1, 2), |_, row| if row == 0 { BLUE } else { RED });
    assert_eq!(&top_blue[54..57], &[0, 0, 255], "the bottom row, red");
    assert_eq!(&top_blue[58..61], &[255, 0, 0], "the top row, blue");
}
