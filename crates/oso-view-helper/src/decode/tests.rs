//! Requests answered in this process, with no sandbox: crafted files are refused from their
//! headers or bounded by the limits, and ordinary ones decode to the pixels they hold.
//!
//! Must not depend on: `serve`.

use std::io::Cursor;
use std::time::{Duration, Instant};

use image::codecs::gif::GifEncoder;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::codecs::webp::WebPEncoder;
use image::{Delay, DynamicImage, Frame, ImageEncoder, ImageFormat, Rgb, Rgba, RgbaImage};
use moxcms::ColorProfile;
use oso_view::limits::{MAP_LEN, MAX_FRAMES};
use oso_view::message::{Format, Refusal, Reply};

use super::{decode, probe};
use crate::picture::demultiply;

/// A 1 × 1 RGBA PNG whose one IDAT chunk inflates to 64 MiB of zeros, made with Python's
/// `zlib.compress(b"\0" * (64 << 20), 9)`: its header needs 5 bytes of it.
const ZLIB_BOMB: &[u8] = include_bytes!("../../tests/fixtures/zlib-bomb.png");

/// A file holding `bytes`, already unlinked.
fn fd(bytes: &[u8]) -> std::fs::File {
    let mut name = [0u8; 8];
    oso_platform::random::fill(&mut name).unwrap();
    let name: String = name.iter().map(|byte| format!("{byte:02x}")).collect();
    let path = std::env::temp_dir().join(format!("oso-view-decode-{name}"));
    std::fs::write(&path, bytes).unwrap();
    let file = std::fs::File::open(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    file
}

fn png(image: &RgbaImage) -> Vec<u8> {
    let mut bytes = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
        .unwrap();
    bytes
}

/// A GIF of `frames` frames, 2 × 1, the `n`th red `n` and blue 255 - `n`, 30 ms each.
fn gif(frames: u32) -> Vec<u8> {
    let mut bytes = Vec::new();
    {
        let mut encoder = GifEncoder::new(&mut bytes);
        let frames = (0..frames).map(|n| {
            let shade = u8::try_from(n % 256).unwrap();
            let image = RgbaImage::from_pixel(2, 1, Rgba([shade, 0, 255 - shade, 255]));
            Frame::from_parts(image, 0, 0, Delay::from_numer_denom_ms(30, 1))
        });
        encoder.encode_frames(frames).unwrap();
    }
    bytes
}

/// A PNG claiming `width` × `height`, with no pixel data.
fn claimed_png(width: u32, height: u32) -> Vec<u8> {
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut bytes, b"IHDR", &ihdr);
    // An empty zlib stream: the reader gives the header once data begins.
    chunk(&mut bytes, b"IDAT", b"\x78\x9c\x03\x00\x00\x00\x00\x01");
    chunk(&mut bytes, b"IEND", &[]);
    bytes
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&u32::try_from(data.len()).unwrap().to_be_bytes());
    let start = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

/// CRC-32 as PNG's chunks use it.
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn map() -> Vec<u8> {
    vec![0u8; MAP_LEN]
}

#[test]
fn a_png_probes_and_decodes_to_its_pixels() {
    let mut image = RgbaImage::from_pixel(3, 2, Rgba([10, 20, 30, 255]));
    image.put_pixel(2, 1, Rgba([200, 100, 50, 128]));
    let bytes = png(&image);
    assert_eq!(
        probe(1, fd(&bytes), &mut None),
        Reply::Info {
            id: 1,
            format: Format::Png,
            width: 3,
            height: 2,
            frames: 1,
            orientation: 1,
        }
    );
    let mut out = map();
    let reply = decode(2, fd(&bytes), (100, 100, 0), &mut out, &mut None);
    assert_eq!(
        reply,
        Reply::Pixels {
            id: 2,
            width: 3,
            height: 2,
            frame: 0,
            delay_ms: 0
        }
    );
    assert_eq!(&out[..4], &[10, 20, 30, 255]);
    assert_eq!(&out[20..24], &[200, 100, 50, 128], "straight alpha");
}

#[test]
fn a_picture_comes_back_scaled_down_to_fit() {
    let bytes = png(&RgbaImage::from_pixel(400, 100, Rgba([0, 0, 0, 255])));
    let mut out = map();
    let reply = decode(1, fd(&bytes), (100, 100, 0), &mut out, &mut None);
    assert!(
        matches!(
            reply,
            Reply::Pixels {
                width: 100,
                height: 25,
                ..
            }
        ),
        "{reply:?}"
    );
}

/// A picture of one colour, which `encoder` writes, with a Display P3 profile if `p3`.
fn flat<E: ImageEncoder>(mut encoder: E, colour: [u8; 3], p3: bool) {
    if p3 {
        let profile = ColorProfile::new_display_p3().encode().unwrap();
        encoder.set_icc_profile(profile).unwrap();
    }
    let image = image::RgbImage::from_pixel(16, 16, Rgb(colour));
    DynamicImage::from(image)
        .write_with_encoder(encoder)
        .unwrap();
}

#[test]
fn a_stills_profile_turns_its_colours_into_srgb() {
    // Display P3's pink, which sRGB writes as the second. Without a profile it is what it says.
    let (pink, in_srgb) = ([199, 50, 137], [217, 25, 140]);
    for (p3, want) in [(true, in_srgb), (false, pink)] {
        let (mut png, mut jpeg, mut webp) = (Vec::new(), Vec::new(), Vec::new());
        flat(PngEncoder::new(&mut png), pink, p3);
        flat(JpegEncoder::new_with_quality(&mut jpeg, 100), pink, p3);
        flat(WebPEncoder::new_lossless(&mut webp), pink, p3);
        for (name, bytes) in [("png", png), ("jpeg", jpeg), ("webp", webp)] {
            let mut out = map();
            let reply = decode(1, fd(&bytes), (8, 8, 0), &mut out, &mut None);
            assert!(matches!(reply, Reply::Pixels { width: 8, .. }), "{name}");
            let near = out[..3].iter().zip(want).all(|(a, b)| a.abs_diff(b) <= 3);
            assert!(near, "{name}, p3 {p3}: {:?}, not {want:?}", &out[..4]);
            assert_eq!(out[3], 255, "{name}");
        }
    }
}

#[test]
fn a_tiny_file_that_claims_a_huge_size_is_refused_from_its_header() {
    let bytes = claimed_png(100_000, 100_000);
    assert!(bytes.len() < 80);
    let refused = Reply::Refused {
        id: 1,
        refusal: Refusal::TooLarge {
            width: 100_000,
            height: 100_000,
        },
    };
    assert_eq!(probe(1, fd(&bytes), &mut None), refused);
    let mut out = map();
    assert_eq!(
        decode(1, fd(&bytes), (100, 100, 0), &mut out, &mut None),
        refused
    );
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="100000" height="100000"/>"#;
    assert!(matches!(
        probe(2, fd(svg), &mut None),
        Reply::Refused {
            refusal: Refusal::TooLarge { .. },
            ..
        }
    ));
}

#[test]
fn a_zlib_bomb_inflates_no_more_than_its_header_needs() {
    let started = Instant::now();
    let mut out = map();
    let reply = decode(1, fd(ZLIB_BOMB), (100, 100, 0), &mut out, &mut None);
    assert!(
        matches!(
            reply,
            Reply::Pixels {
                width: 1,
                height: 1,
                ..
            } | Reply::Failed { .. }
        ),
        "{reply:?}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn an_animation_s_frames_and_their_delays() {
    let bytes = gif(3);
    assert!(matches!(
        probe(1, fd(&bytes), &mut None),
        Reply::Info {
            format: Format::Gif,
            frames: 3,
            ..
        }
    ));
    let mut out = map();
    let reply = decode(2, fd(&bytes), (10, 10, 2), &mut out, &mut None);
    assert!(
        matches!(
            reply,
            Reply::Pixels {
                frame: 2,
                delay_ms: 30,
                ..
            }
        ),
        "{reply:?}"
    );
    // GIF's palette keeps these colours exactly.
    assert_eq!(&out[..4], &[2, 0, 253, 255]);
    assert_eq!(
        decode(3, fd(&bytes), (10, 10, 3), &mut out, &mut None),
        Reply::Refused {
            id: 3,
            refusal: Refusal::NoFrame
        }
    );
}

#[test]
fn a_gif_of_ten_thousand_frames_shows_only_its_first() {
    let bytes = gif(10_000);
    let reply = probe(1, fd(&bytes), &mut None);
    assert!(matches!(reply, Reply::Info { frames: 1, .. }), "{reply:?}");
    let mut out = map();
    assert!(matches!(
        decode(2, fd(&bytes), (10, 10, MAX_FRAMES), &mut out, &mut None),
        Reply::Refused {
            refusal: Refusal::NoFrame,
            ..
        }
    ));
}

#[test]
fn an_svg_draws_with_no_image_it_names_and_unknown_bytes_are_refused() {
    let svg = br##"<?xml version="1.0"?>
<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="4" height="2">
  <rect width="2" height="2" fill="#ff0000"/>
  <image href="/etc/hosts" x="2" width="2" height="2"/>
</svg>"##;
    let mut out = map();
    let reply = decode(1, fd(svg), (4, 2, 0), &mut out, &mut None);
    assert!(
        matches!(
            reply,
            Reply::Pixels {
                width: 4,
                height: 2,
                ..
            }
        ),
        "{reply:?}"
    );
    assert_eq!(&out[..4], &[255, 0, 0, 255]);
    assert_eq!(
        &out[12..16],
        &[0, 0, 0, 0],
        "the image it names is not drawn"
    );
    assert_eq!(
        probe(2, fd(b"just some text"), &mut None),
        Reply::Refused {
            id: 2,
            refusal: Refusal::Unknown
        }
    );
    assert!(matches!(
        probe(3, fd(b"\x89PNG\r\n\x1a\nbroken"), &mut None),
        Reply::Failed { id: 3 }
    ));
}

#[test]
fn demultiplying_restores_straight_colour() {
    let mut pixels = [64, 32, 0, 128, 10, 20, 30, 255, 9, 9, 9, 0];
    demultiply(&mut pixels);
    assert_eq!(pixels, [128, 64, 0, 128, 10, 20, 30, 255, 9, 9, 9, 0]);
}

/// The red of frame `n` of [`gif`], as decoded.
fn red_of(out: &[u8]) -> u8 {
    out[0]
}

#[test]
fn an_animation_played_forward_decodes_each_frame_once() {
    let bytes = gif(4);
    let file = fd(&bytes);
    // One file, sent again for each request as oso sends it.
    let again = || file.try_clone().unwrap();
    let mut kept = None;
    let mut out = map();
    for frame in 0..4 {
        let reply = decode(1, again(), (2, 1, frame), &mut out, &mut kept);
        assert!(
            matches!(reply, Reply::Pixels { delay_ms: 30, .. }),
            "{reply:?}"
        );
        assert_eq!(red_of(&out), u8::try_from(frame).unwrap());
    }
    let decoded = |kept: &Option<crate::animation::Animation>| kept.as_ref().unwrap().decoded;
    assert_eq!(decoded(&kept), 4, "each once");
    // The same frame again, as a second view asks for it: nothing more is decoded.
    decode(1, again(), (1, 1, 3), &mut out, &mut kept);
    assert_eq!(decoded(&kept), 4);
    // An earlier frame starts the decoder again.
    decode(1, again(), (2, 1, 1), &mut out, &mut kept);
    assert_eq!((decoded(&kept), red_of(&out)), (6, 1));
    assert_eq!(
        decode(1, again(), (2, 1, 4), &mut out, &mut kept),
        Reply::Refused {
            id: 1,
            refusal: Refusal::NoFrame
        }
    );
}

#[test]
fn another_file_is_not_served_from_the_kept_animation_and_lets_go_of_it() {
    let mut kept = None;
    let mut out = map();
    decode(1, fd(&gif(3)), (2, 1, 2), &mut out, &mut kept);
    assert_eq!(red_of(&out), 2);
    // Another file, of other frames: its own, read anew.
    let other = {
        let mut bytes = Vec::new();
        let mut encoder = GifEncoder::new(&mut bytes);
        let frames = (0..3).map(|_| {
            let image = RgbaImage::from_pixel(2, 1, Rgba([200, 0, 0, 255]));
            Frame::from_parts(image, 0, 0, Delay::from_numer_denom_ms(30, 1))
        });
        encoder.encode_frames(frames).unwrap();
        drop(encoder);
        bytes
    };
    decode(2, fd(&other), (2, 1, 2), &mut out, &mut kept);
    assert_eq!(red_of(&out), 200);
    assert_eq!(kept.as_ref().unwrap().decoded, 3);
    // Any request for another file lets go of it first, a probe too.
    probe(3, fd(&gif(2)), &mut kept);
    assert!(kept.is_none());
}

#[test]
fn a_file_changed_in_place_is_read_anew() {
    let path = std::env::temp_dir().join(format!("oso-view-changed-{}", std::process::id()));
    let open = || std::fs::File::open(&path).unwrap();
    let mut kept = None;
    let mut out = map();
    std::fs::write(&path, gif(3)).unwrap();
    decode(1, open(), (2, 1, 2), &mut out, &mut kept);
    assert_eq!(red_of(&out), 2);
    // The same inode, written again with frames whose red is 100 more.
    let mut bytes = Vec::new();
    {
        let mut encoder = GifEncoder::new(&mut bytes);
        let frames = (0..3u8).map(|n| {
            let image = RgbaImage::from_pixel(2, 1, Rgba([100 + n, 0, 155 - n, 255]));
            Frame::from_parts(image, 0, 0, Delay::from_numer_denom_ms(30, 1))
        });
        encoder.encode_frames(frames).unwrap();
    }
    std::thread::sleep(std::time::Duration::from_millis(10));
    std::fs::write(&path, &bytes).unwrap();
    decode(1, open(), (2, 1, 2), &mut out, &mut kept);
    std::fs::remove_file(&path).unwrap();
    assert_eq!(red_of(&out), 102);
}
