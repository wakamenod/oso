//! The pictures the e2e flows hold as bytes, as oso links no encoder, checked against what
//! `image`'s encoders make of them: a JPEG of two halves and a GIF of three frames (ADR 0231).
//! Setting `OSO_E2E_BYTES` to a directory writes each again there, as Rust. Also the animation an
//! app check of step 4c opens, written where `OSO_CHECK_GIF` says.
//!
//! Must not depend on: `serve`.

use image::codecs::gif::GifEncoder;
use image::codecs::jpeg::JpegEncoder;
use image::{Delay, Frame, Rgb, RgbImage, Rgba, RgbaImage};

/// The e2e flows' file, whose byte arrays must be what this file's encoders make.
const E2E_IMAGES: &str = include_str!("../../../oso/tests/e2e/images.rs");

/// The e2e flow's picture, 32 × 16, red on the left and blue on the right, as a JPEG at
/// quality 90 with no metadata.
pub(super) fn halves_jpeg() -> Vec<u8> {
    let picture = RgbImage::from_fn(32, 16, |column, _| {
        if column < 16 {
            Rgb([255, 0, 0])
        } else {
            Rgb([0, 0, 255])
        }
    });
    let mut bytes = Vec::new();
    JpegEncoder::new_with_quality(&mut bytes, 90)
        .encode_image(&picture)
        .unwrap();
    bytes
}

/// The e2e flow's animation, 8 × 8, its three frames red, green and blue, 100 ms each, played
/// once.
pub(super) fn frames_gif() -> Vec<u8> {
    let mut bytes = Vec::new();
    {
        let mut encoder = GifEncoder::new(&mut bytes);
        let frames = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]].map(|colour| {
            let image = RgbaImage::from_pixel(8, 8, Rgba(colour));
            Frame::from_parts(image, 0, 0, Delay::from_numer_denom_ms(100, 1))
        });
        encoder.encode_frames(frames).unwrap();
    }
    bytes
}

/// The bytes of the e2e flows' constant `name`, read from their source.
fn e2e_bytes(name: &str) -> Vec<u8> {
    let opening = format!("const {name}: &[u8] = &[");
    let start = E2E_IMAGES
        .find(&opening)
        .unwrap_or_else(|| panic!("the e2e flows hold {name}"));
    let numbers = &E2E_IMAGES[start + opening.len()..];
    numbers[..numbers.find("];").unwrap()]
        .split(',')
        .map(str::trim)
        .filter(|number| !number.is_empty())
        .map(|number| number.parse().unwrap())
        .collect()
}

/// Checks the e2e flows' `name` is `made`, writing `made` as Rust to `OSO_E2E_BYTES` first if it
/// names a directory.
fn check(name: &str, made: &[u8]) {
    if let Some(directory) = std::env::var_os("OSO_E2E_BYTES") {
        let numbers: Vec<String> = made.iter().map(u8::to_string).collect();
        let text = format!("const {name}: &[u8] = &[{}];\n", numbers.join(", "));
        let path = std::path::Path::new(&directory).join(format!("{name}.rs"));
        std::fs::write(path, text).unwrap();
    }
    assert_eq!(e2e_bytes(name), made, "{name}");
}

#[test]
fn the_e2e_flows_jpeg_is_what_the_encoder_makes_of_its_picture() {
    check("HALVES_JPEG", &halves_jpeg());
}

#[test]
fn the_e2e_flows_gif_is_what_the_encoder_makes_of_its_frames() {
    check("FRAMES_GIF", &frames_gif());
}

/// A sky 320 × 200 over green ground, a sun crossing it in six frames of 150 ms each.
fn check_gif() -> Vec<u8> {
    let mut bytes = Vec::new();
    {
        let mut encoder = GifEncoder::new(&mut bytes);
        let frames = (0..6i64).map(|at| {
            let (sun_x, sun_y) = (40 + at * 48, 110 - at * 12);
            let image = RgbaImage::from_fn(320, 200, |column, row| {
                let (dx, dy) = (i64::from(column) - sun_x, i64::from(row) - sun_y);
                if dx * dx + dy * dy < 22 * 22 {
                    Rgba([250, 170, 40, 255])
                } else if row >= 150 {
                    Rgba([60, 140, 60, 255])
                } else {
                    Rgba([90, 160, 240, 255])
                }
            });
            Frame::from_parts(image, 0, 0, Delay::from_numer_denom_ms(150, 1))
        });
        encoder.encode_frames(frames).unwrap();
    }
    bytes
}

/// Writes the animation an app check of image-mode's animation keys opens to the path
/// `OSO_CHECK_GIF` names. Without the variable it writes nothing.
#[test]
#[ignore = "writes the app check's animation where OSO_CHECK_GIF says"]
fn write_the_check_animation() {
    if let Some(path) = std::env::var_os("OSO_CHECK_GIF") {
        std::fs::write(path, check_gif()).unwrap();
    }
}
