//! A JPEG's EXIF orientation, read by the probe (ADR 0231): each code as it stands, none or a
//! damaged one as 1, and none read from other formats.
//!
//! Must not depend on: `serve`.

use std::io::Cursor;
use std::os::fd::OwnedFd;

use image::{ImageFormat, Rgb, RgbImage};
use oso_view::message::{Format, Reply};

use super::e2e_tests::halves_jpeg;
use super::probe;

/// A descriptor of a file holding `bytes`, already unlinked.
fn fd(bytes: &[u8]) -> OwnedFd {
    let mut name = [0u8; 8];
    oso_platform::random::fill(&mut name).unwrap();
    let name: String = name.iter().map(|byte| format!("{byte:02x}")).collect();
    let path = std::env::temp_dir().join(format!("oso-view-orientation-{name}"));
    std::fs::write(&path, bytes).unwrap();
    let file = std::fs::File::open(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    file.into()
}

/// `jpeg` with an APP1 segment after its start that holds `exif`, as a camera writes it.
fn with_app1(jpeg: &[u8], exif: &[u8]) -> Vec<u8> {
    let len = u16::try_from(2 + exif.len()).unwrap();
    let mut out = jpeg[..2].to_vec();
    out.extend_from_slice(&[0xff, 0xe1]);
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(exif);
    out.extend_from_slice(&jpeg[2..]);
    out
}

/// An Exif segment's body, little-endian, whose one entry gives orientation `code`.
fn exif(code: u8) -> Vec<u8> {
    let mut out = b"Exif\0\0II\x2a\0\x08\0\0\0".to_vec();
    // One entry: tag 274, SHORT, count 1, the value; then no next directory.
    out.extend_from_slice(&[1, 0, 0x12, 0x01, 3, 0, 1, 0, 0, 0, code, 0, 0, 0]);
    out.extend_from_slice(&[0, 0, 0, 0]);
    out
}

/// The orientation the probe gives `bytes`.
fn probed(bytes: &[u8]) -> u8 {
    match probe(1, fd(bytes), &mut None) {
        Reply::Info { orientation, .. } => orientation,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_jpeg_s_exif_orientation_is_read_as_its_code() {
    let jpeg = halves_jpeg();
    assert_eq!(probed(&jpeg), 1, "none");
    for code in 1..=8 {
        let reply = probe(1, fd(&with_app1(&jpeg, &exif(code))), &mut None);
        assert!(
            matches!(
                reply,
                Reply::Info {
                    format: Format::Jpeg,
                    width: 32,
                    height: 16,
                    orientation,
                    ..
                } if orientation == code
            ),
            "{code}: {reply:?}"
        );
    }
}

#[test]
fn a_code_past_the_eight_or_a_damaged_segment_reads_as_none() {
    let jpeg = halves_jpeg();
    assert_eq!(probed(&with_app1(&jpeg, &exif(0))), 1);
    assert_eq!(probed(&with_app1(&jpeg, &exif(9))), 1);
    let mut cut = exif(6);
    cut.truncate(12);
    assert_eq!(probed(&with_app1(&jpeg, &cut)), 1);
    assert_eq!(probed(&with_app1(&jpeg, b"Exif\0\0XX")), 1);
}

#[test]
fn only_a_jpeg_s_orientation_is_read() {
    let mut png = Vec::new();
    RgbImage::from_pixel(2, 1, Rgb([1, 2, 3]))
        .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
        .unwrap();
    assert_eq!(probed(&png), 1);
}
