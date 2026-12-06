//! Pictures through a running instance (ADR 0231, step 4a): a picture's file opens in
//! image-mode, read-only, and on macOS, the one OS with the view helper so far, the window draws
//! it at one of its pixels to one of the screen's, from the text area's top left.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. Which file takes
//! which mode, how a picture is fitted, and the helper's decoding are in unit tests.

use std::time::{Duration, Instant};

use super::harness::{App, Scratch};
use super::png::Png;

/// The picture's size, in pixels.
const SIZE: (u32, u32) = (64, 48);

/// Its one colour, sRGB.
const RED: [u8; 3] = [255, 0, 0];

/// A BMP of `width` × `height` pixels, all `colour`: 24 bits a pixel, rows bottom to top, each
/// padded to four bytes, uncompressed. Made here, so the flow reads no file but its own.
fn bmp((width, height): (u32, u32), [red, green, blue]: [u8; 3]) -> Vec<u8> {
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
    for _ in 0..height {
        let start = out.len();
        for _ in 0..width {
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

#[test]
fn the_flow_s_picture_is_the_size_it_says() {
    let bytes = bmp((3, 2), RED);
    // Two rows of three pixels, each padded from 9 bytes to 12.
    assert_eq!(bytes.len(), 54 + 24);
    assert_eq!(&bytes[54..57], &[0, 0, 255]);
    assert_eq!(&bytes[63..66], &[0, 0, 0]);
}
