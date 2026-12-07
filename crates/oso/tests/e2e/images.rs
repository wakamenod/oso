//! Pictures through a running instance (ADR 0231, steps 4a to 4d): a picture's file opens in
//! image-mode, read-only, and where the view helper has a sandbox, macOS and Linux on x86_64 and
//! aarch64 (ADR 0251), the window draws it at one of its pixels to one of the screen's, from the
//! text area's top left; image-mode's keys turn, flip and zoom it; `n` and `p` visit the
//! directory's other pictures in place of its buffer, and `C-c C-c` shows its file as text and
//! back; a JPEG first shows as its EXIF orientation says; and a GIF's frames show with `f`, `b`
//! and `F`, `RET` plays it once, and its frames are kept decoded to play again.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. Which file takes
//! which mode, how a picture is fitted, and the helper's decoding are in unit tests.

use std::time::{Duration, Instant};

use serde_json::Value;

use super::harness::{App, Scratch};
use super::png::Png;

/// Whether the view helper starts here: where oso has a sandbox for it (ADR 0251). Elsewhere a
/// picture's buffer opens in image-mode and draws nothing.
pub(crate) const PICTURES: bool = cfg!(any(
    target_os = "macos",
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    )
));

/// The picture's size, in pixels.
const SIZE: (u32, u32) = (64, 48);

/// Its one colour, sRGB.
const RED: [u8; 3] = [255, 0, 0];

/// The keys' flow's picture's right half, sRGB.
const BLUE: [u8; 3] = [0, 0, 255];

/// A BMP of `width` × `height` pixels, all `colour`.
pub(crate) fn bmp(size: (u32, u32), colour: [u8; 3]) -> Vec<u8> {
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
    if !PICTURES {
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
    if !PICTURES {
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
    app.wait_for("image-mode", |state| {
        state["buffer"]["read_only"] == "image"
    });
    // No view helper starts where oso has no sandbox for it, so nothing is decoded there.
    if !PICTURES {
        return;
    }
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

/// A 32 × 16 JPEG, red on the left and blue on the right, with no metadata: `image`'s encoder's
/// output at quality 90, which the view helper's tests check it still is. Kept as bytes, as oso
/// links no encoder; `OSO_E2E_BYTES=<directory>` on that test writes them again.
const HALVES_JPEG: &[u8] = &[
    255, 216, 255, 224, 0, 16, 74, 70, 73, 70, 0, 1, 2, 0, 0, 1, 0, 1, 0, 0, 255, 192, 0, 17, 8, 0,
    16, 0, 32, 3, 1, 17, 0, 2, 17, 1, 3, 17, 1, 255, 219, 0, 67, 0, 3, 2, 2, 3, 2, 2, 3, 3, 3, 3,
    4, 3, 3, 4, 5, 8, 5, 5, 4, 4, 5, 10, 7, 7, 6, 8, 12, 10, 12, 12, 11, 10, 11, 11, 13, 14, 18,
    16, 13, 14, 17, 14, 11, 11, 16, 22, 16, 17, 19, 20, 21, 21, 21, 12, 15, 23, 24, 22, 20, 24, 18,
    20, 21, 20, 255, 219, 0, 67, 1, 3, 4, 4, 5, 4, 5, 9, 5, 5, 9, 20, 13, 11, 13, 20, 20, 20, 20,
    20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20,
    20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 255,
    196, 0, 31, 0, 0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9,
    10, 11, 255, 196, 0, 181, 16, 0, 2, 1, 3, 3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 125, 1, 2, 3, 0, 4,
    17, 5, 18, 33, 49, 65, 6, 19, 81, 97, 7, 34, 113, 20, 50, 129, 145, 161, 8, 35, 66, 177, 193,
    21, 82, 209, 240, 36, 51, 98, 114, 130, 9, 10, 22, 23, 24, 25, 26, 37, 38, 39, 40, 41, 42, 52,
    53, 54, 55, 56, 57, 58, 67, 68, 69, 70, 71, 72, 73, 74, 83, 84, 85, 86, 87, 88, 89, 90, 99,
    100, 101, 102, 103, 104, 105, 106, 115, 116, 117, 118, 119, 120, 121, 122, 131, 132, 133, 134,
    135, 136, 137, 138, 146, 147, 148, 149, 150, 151, 152, 153, 154, 162, 163, 164, 165, 166, 167,
    168, 169, 170, 178, 179, 180, 181, 182, 183, 184, 185, 186, 194, 195, 196, 197, 198, 199, 200,
    201, 202, 210, 211, 212, 213, 214, 215, 216, 217, 218, 225, 226, 227, 228, 229, 230, 231, 232,
    233, 234, 241, 242, 243, 244, 245, 246, 247, 248, 249, 250, 255, 196, 0, 31, 1, 0, 3, 1, 1, 1,
    1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 255, 196, 0, 181, 17, 0,
    2, 1, 2, 4, 4, 3, 4, 7, 5, 4, 4, 0, 1, 2, 119, 0, 1, 2, 3, 17, 4, 5, 33, 49, 6, 18, 65, 81, 7,
    97, 113, 19, 34, 50, 129, 8, 20, 66, 145, 161, 177, 193, 9, 35, 51, 82, 240, 21, 98, 114, 209,
    10, 22, 36, 52, 225, 37, 241, 23, 24, 25, 26, 38, 39, 40, 41, 42, 53, 54, 55, 56, 57, 58, 67,
    68, 69, 70, 71, 72, 73, 74, 83, 84, 85, 86, 87, 88, 89, 90, 99, 100, 101, 102, 103, 104, 105,
    106, 115, 116, 117, 118, 119, 120, 121, 122, 130, 131, 132, 133, 134, 135, 136, 137, 138, 146,
    147, 148, 149, 150, 151, 152, 153, 154, 162, 163, 164, 165, 166, 167, 168, 169, 170, 178, 179,
    180, 181, 182, 183, 184, 185, 186, 194, 195, 196, 197, 198, 199, 200, 201, 202, 210, 211, 212,
    213, 214, 215, 216, 217, 218, 226, 227, 228, 229, 230, 231, 232, 233, 234, 242, 243, 244, 245,
    246, 247, 248, 249, 250, 255, 218, 0, 12, 3, 1, 0, 2, 17, 3, 17, 0, 63, 0, 249, 210, 191, 12,
    63, 213, 48, 160, 15, 2, 175, 247, 24, 255, 0, 29, 2, 128, 61, 246, 191, 195, 147, 253, 139,
    10, 0, 240, 42, 255, 0, 113, 143, 241, 208, 40, 3, 255, 217,
];

/// `jpeg` with an APP1 Exif segment after its start, little-endian, whose one entry gives
/// orientation `code`, as a camera writes it.
fn with_orientation(jpeg: &[u8], code: u8) -> Vec<u8> {
    let mut exif = b"Exif\0\0II\x2a\0\x08\0\0\0".to_vec();
    // One entry: tag 274, SHORT, count 1, the value; then no next directory.
    exif.extend_from_slice(&[
        1, 0, 0x12, 0x01, 3, 0, 1, 0, 0, 0, code, 0, 0, 0, 0, 0, 0, 0,
    ]);
    let len = u16::try_from(2 + exif.len()).unwrap();
    let mut out = jpeg[..2].to_vec();
    out.extend_from_slice(&[0xff, 0xe1]);
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(&exif);
    out.extend_from_slice(&jpeg[2..]);
    out
}

/// The middles of the screenshot's mostly red and mostly blue pixels, and how many of each: a
/// JPEG's colours are near its picture's, not equal.
fn jpeg_halves(shot: &Png) -> ((f64, f64, usize), (f64, f64, usize)) {
    let mut sums = [(0.0, 0.0, 0); 2];
    for (at, pixel) in shot.rgba.chunks_exact(4).enumerate() {
        let side = match (pixel[0], pixel[1], pixel[2]) {
            (200.., ..60, ..60) => 0,
            (..60, ..60, 200..) => 1,
            _ => continue,
        };
        let at = at as u32;
        sums[side].0 += f64::from(at % shot.width);
        sums[side].1 += f64::from(at / shot.width);
        sums[side].2 += 1;
    }
    let middle = |(x, y, n): (f64, f64, usize)| (x / n.max(1) as f64, y / n.max(1) as f64, n);
    (middle(sums[0]), middle(sums[1]))
}

/// `state`'s turn in degrees and its shown size, once shown.
fn turn(state: &Value) -> Option<(u64, u64, u64)> {
    let shown = shown(state)?;
    Some((
        shown["rotation"].as_u64()?,
        shown["width"].as_u64()?,
        shown["height"].as_u64()?,
    ))
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_jpeg_turns_as_its_exif_orientation_says() {
    let scratch = Scratch::new("image-exif");
    // Orientation 6: shown turned a quarter clockwise, so its left half is on top.
    let file = scratch.write("turned.jpg", &with_orientation(HALVES_JPEG, 6));
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    app.wait_for("image-mode", |state| {
        state["buffer"]["read_only"] == "image"
    });
    // No view helper starts where oso has no sandbox for it, so nothing is decoded there.
    if !PICTURES {
        return;
    }
    let state = app.wait_for("turned as its orientation says", |state| {
        turn(state) == Some((90, 16, 32))
    });
    let picture = state["buffers"]
        .as_array()
        .and_then(|buffers| buffers.iter().find(|buffer| buffer["kind"] == "image"))
        .map(|buffer| buffer["image"].clone())
        .unwrap();
    assert_eq!(picture["orientation"], 6);
    assert_eq!(
        (&picture["width"], &picture["height"]),
        (&32.into(), &16.into())
    );
    if PICTURES {
        let started = Instant::now();
        loop {
            let (red, blue) = jpeg_halves(&app.screenshot());
            if red.2 >= 150 && blue.2 >= 150 && red.1 + 4.0 < blue.1 {
                break;
            }
            assert!(
                started.elapsed() < Duration::from_secs(10),
                "red above blue: red {red:?}, blue {blue:?}"
            );
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    // A turn on top of it, then `s 0` back to the file's.
    app.send_keys("i r");
    app.wait_for("half a turn", |state| turn(state) == Some((180, 32, 16)));
    app.send_keys("s 0");
    app.wait_for("as the file says again", |state| {
        turn(state) == Some((90, 16, 32))
    });

    // `s r 0` is the file's own turn too, as in Emacs.
    app.send_keys("i r");
    app.wait_for("half a turn again", |state| {
        turn(state) == Some((180, 32, 16))
    });
    app.send_keys("s r");
    app.wait_for("the angle's prompt", |state| {
        state["prompts"]
            .as_array()
            .is_some_and(|prompts| !prompts.is_empty())
    });
    app.send_keys("0 RET");
    app.wait_for("s r 0", |state| turn(state) == Some((90, 16, 32)));
}

/// An 8 × 8 GIF of three frames, red, green and blue, 100 ms each, played once: `image`'s
/// encoder's output, which the view helper's tests check it still is. Kept as bytes, as oso links
/// no encoder; `OSO_E2E_BYTES=<directory>` on that test writes them again.
const FRAMES_GIF: &[u8] = &[
    71, 73, 70, 56, 57, 97, 8, 0, 8, 0, 128, 0, 0, 0, 0, 0, 0, 0, 0, 33, 249, 4, 8, 10, 0, 0, 0,
    44, 0, 0, 0, 0, 8, 0, 8, 0, 128, 255, 0, 0, 0, 0, 0, 2, 7, 132, 143, 169, 203, 237, 93, 0, 0,
    33, 249, 4, 8, 10, 0, 0, 0, 44, 0, 0, 0, 0, 8, 0, 8, 0, 128, 0, 255, 0, 0, 0, 0, 2, 7, 132,
    143, 169, 203, 237, 93, 0, 0, 33, 249, 4, 8, 10, 0, 0, 0, 44, 0, 0, 0, 0, 8, 0, 8, 0, 128, 0,
    0, 255, 0, 0, 0, 2, 7, 132, 143, 169, 203, 237, 93, 0, 0, 59,
];

/// The GIF's second frame, sRGB.
const GREEN: [u8; 3] = [0, 255, 0];

/// The animation's frame, from 1, and whether it plays, as `state` gives them.
fn frame(state: &Value) -> Option<(u64, bool)> {
    let buffers = state["buffers"].as_array()?;
    let picture = buffers.iter().find(|buffer| buffer["kind"] == "image")?;
    let image = &picture["image"];
    Some((image["frame"].as_u64()?, image["playing"].as_bool()?))
}

/// How many of the picture's frames oso keeps decoded, as `state` gives it.
fn cached(state: &Value) -> Option<u64> {
    let buffers = state["buffers"].as_array()?;
    let picture = buffers.iter().find(|buffer| buffer["kind"] == "image")?;
    picture["image"]["cached"].as_u64()
}

/// Waits until the window draws the GIF's frame in `colour`, at least its inside. Where no
/// helper starts there is no picture to look at.
fn wait_for_colour(app: &mut App, colour: [u8; 3]) {
    if !PICTURES {
        return;
    }
    let started = Instant::now();
    loop {
        let drawn = count(&app.screenshot(), colour);
        if drawn >= 36 {
            return;
        }
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "the frame in {colour:?}: {drawn} pixels"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_gif_s_frames_show_with_f_b_and_f_and_ret_plays_it_once() {
    let scratch = Scratch::new("image-frames");
    let file = scratch.write("frames.gif", FRAMES_GIF);
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    app.wait_for("image-mode", |state| {
        state["buffer"]["read_only"] == "image"
    });
    // No view helper starts where oso has no sandbox for it, so nothing is decoded there.
    if !PICTURES {
        return;
    }
    let state = app.wait_for("the first frame, still", |state| {
        frame(state) == Some((1, false))
    });
    assert!(
        state["modeline"]
            .as_str()
            .is_some_and(|line| line.contains("Image[gif] [1/3]")),
        "{}",
        state["modeline"]
    );
    wait_for_colour(&mut app, RED);

    app.send_keys("f");
    let state = app.wait_for("the second", |state| frame(state) == Some((2, false)));
    assert!(
        state["modeline"]
            .as_str()
            .is_some_and(|line| line.contains("[2/3]")),
        "{}",
        state["modeline"]
    );
    wait_for_colour(&mut app, GREEN);
    app.send_keys("F");
    app.wait_for("the frame's prompt", |state| {
        state["prompts"]
            .as_array()
            .is_some_and(|prompts| !prompts.is_empty())
    });
    app.send_keys("3 RET");
    app.wait_for("the third", |state| frame(state) == Some((3, false)));
    wait_for_colour(&mut app, BLUE);
    app.send_keys("b");
    app.wait_for("the second again", |state| frame(state) == Some((2, false)));

    // `RET` plays from the frame shown to the last, and stops there.
    app.send_keys("RET");
    let state = app.wait_for("played once through", |state| {
        frame(state) == Some((3, false))
    });
    wait_for_colour(&mut app, BLUE);
    // Its three frames are kept decoded, at the size the window shows them (step 4d).
    assert_eq!(cached(&state), Some(3), "{state}");

    // Played again, from the kept frames.
    app.send_keys("b");
    app.wait_for("back a frame", |state| frame(state) == Some((2, false)));
    wait_for_colour(&mut app, GREEN);
    app.send_keys("RET");
    app.wait_for("played through again", |state| {
        frame(state) == Some((3, false))
    });
    wait_for_colour(&mut app, BLUE);

    app.send_keys("a +");
    app.wait_for("the new speed said", |state| {
        state["echo"]
            .as_str()
            .is_some_and(|echo| echo.contains("Image speed is now 2"))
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
