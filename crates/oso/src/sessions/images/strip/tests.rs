//! Tests of the metadata taken out of the clipboard's image: images built here, each with the
//! metadata its format can carry, every piece holding the word `CANARY`, come out as the same
//! image without them; what cannot be walked is refused; and broken input never panics.
//!
//! Must not depend on: a decoder. On macOS, `sips` reads the results, as a check that they are
//! still images and of the same size.

use oso_platform::clipboard::ImageKind;

pub(in crate::sessions::images) mod fixtures;

use self::fixtures::*;
use super::{EXIF_HEADER, Refused, orientation, orientation_only};
use crate::channel::png;

// --- What is kept and dropped --------------------------------------------------------------

#[test]
fn the_fixtures_carry_their_metadata() {
    for (kind, dirty, _) in cases() {
        assert!(contains(&dirty, b"CANARY"), "{kind:?}");
    }
    assert!(contains(&dirty_jpeg(), b"CANARY-GPS"));
    assert!(contains(&dirty_png(), b"tIME"));
}

#[test]
fn metadata_goes_and_the_image_and_its_orientation_stay() {
    for (kind, dirty, expected) in cases() {
        let out = stripped(kind, &dirty).unwrap();
        assert!(!contains(&out, b"CANARY"), "{kind:?}");
        assert_eq!(out, expected, "{kind:?}");
        // Stripping again changes nothing.
        assert_eq!(stripped(kind, &out).unwrap(), out, "{kind:?}");
    }
}

#[test]
fn png_text_time_and_vendor_chunks_go() {
    let out = stripped(ImageKind::Png, &dirty_png()).unwrap();
    for kind in [
        b"tEXt", b"zTXt", b"iTXt", b"tIME", b"iDOT", b"caBX", b"vpAg",
    ] {
        assert!(!contains(&out, kind), "{}", String::from_utf8_lossy(kind));
    }
}

#[test]
fn an_image_with_nothing_to_strip_is_written_as_it_came() {
    for (kind, bytes) in clean() {
        assert_eq!(stripped(kind, &bytes).unwrap(), bytes, "{kind:?}");
    }
}

#[test]
fn the_orientation_alone_is_kept_and_written_anew() {
    for little in [true, false] {
        let tiff = exif(Some(8), little);
        assert_eq!(orientation(&tiff), Some(8));
        assert_eq!(orientation(&orientation_only(8)), Some(8));
    }
    // Upright, absent or unreadable: no EXIF at all.
    for tiff in [
        exif(Some(1), true),
        exif(None, false),
        b"II\x2a\0\xff\xff\xff\xff".to_vec(),
    ] {
        assert_eq!(orientation(&tiff), None);
        let jpeg = [
            &[0xFF, 0xD8][..],
            &segment(0xE1, &[EXIF_HEADER, &tiff].concat()),
            &jpeg_frame(),
        ]
        .concat();
        assert_eq!(stripped(ImageKind::Jpeg, &jpeg).unwrap(), clean_jpeg());
    }
    // An Orientation that is not one SHORT is not one.
    let mut wrong = exif(Some(6), false);
    wrong[8 + 2 + 12 + 3] = 4;
    assert_eq!(orientation(&wrong), None);
}

#[test]
fn colour_profiles_and_colour_chunks_stay() {
    let icc = segment(0xE2, b"ICC_PROFILE\0\x01\x01profile");
    let adobe = segment(0xEE, b"Adobe\0\x64\0\0\0\0\x01");
    let jpeg = [&[0xFF, 0xD8][..], &icc, &adobe, &jpeg_frame()].concat();
    assert_eq!(stripped(ImageKind::Jpeg, &jpeg).unwrap(), jpeg);

    let (ihdr, idat, iend) = png_parts();
    let mut kept = png::SIGNATURE.to_vec();
    kept.extend(ihdr);
    for (kind, data) in [
        (b"iCCP", &b"Display P3\0\0profile"[..]),
        (b"gAMA", &[0, 0, 0xB1, 0x8F]),
        (b"cHRM", &[0; 32]),
        (b"cICP", &[1, 13, 0, 1]),
        (b"sBIT", &[8, 8, 8]),
        (b"bKGD", &[0, 0, 0, 0, 0, 0]),
    ] {
        kept.extend(png_chunk(kind, data));
    }
    kept.extend(idat);
    kept.extend(iend);
    assert_eq!(stripped(ImageKind::Png, &kept).unwrap(), kept);

    let iccp = riff_chunk(b"ICCP", b"profile");
    let with_icc = webp(
        &[
            vp8x(0x20 | 0x04),
            iccp.clone(),
            vp8l(),
            riff_chunk(b"XMP ", b"CANARY"),
        ]
        .concat(),
    );
    assert_eq!(
        stripped(ImageKind::Webp, &with_icc).unwrap(),
        webp(&[vp8x(0x20), iccp, vp8l()].concat())
    );
}

#[test]
fn a_webp_animation_keeps_its_frames() {
    let frame = [&[0u8; 16][..], &vp8l()].concat();
    let animated = [
        vp8x(0x02 | 0x08),
        riff_chunk(b"ANIM", &[0, 0, 0, 0, 0, 0]),
        riff_chunk(b"ANMF", &frame),
        riff_chunk(b"ANMF", &frame),
        riff_chunk(b"EXIF", &exif(None, true)),
    ]
    .concat();
    let expected = [
        vp8x(0x02),
        riff_chunk(b"ANIM", &[0, 0, 0, 0, 0, 0]),
        riff_chunk(b"ANMF", &frame),
        riff_chunk(b"ANMF", &frame),
    ]
    .concat();
    assert_eq!(
        stripped(ImageKind::Webp, &webp(&animated)).unwrap(),
        webp(&expected)
    );
}

#[test]
fn a_simple_webp_keeps_its_image_chunk_alone() {
    let extra = webp(&[vp8l(), riff_chunk(b"EXIF", b"CANARY")].concat());
    assert_eq!(stripped(ImageKind::Webp, &extra).unwrap(), clean_webp());
}

#[test]
fn a_jpeg_scan_keeps_stuffed_bytes_restarts_and_later_scans() {
    let frame = jpeg_frame();
    let (tables, _) = frame.split_at(frame.len() - SCAN);
    let sos = segment(0xDA, &[1, 1, 0x00, 0, 63, 0]);
    let jpeg = [
        &[0xFF, 0xD8][..],
        &segment(0xDD, &[0, 1]),
        tables,
        &sos,
        &[0x12, 0xFF, 0x00, 0x34, 0xFF, 0xD0, 0x56, 0xFF, 0xD1, 0x78],
        &segment(
            0xC4,
            &[0x10, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        ),
        &sos,
        &[0x9A],
        &[0xFF, 0xD9],
    ]
    .concat();
    assert_eq!(stripped(ImageKind::Jpeg, &jpeg).unwrap(), jpeg);
    // A comment between the scans goes.
    let with_comment = [
        &jpeg[..jpeg.len() - SCAN],
        &segment(0xFE, b"CANARY"),
        &jpeg[jpeg.len() - SCAN..],
    ]
    .concat();
    assert_eq!(stripped(ImageKind::Jpeg, &with_comment).unwrap(), jpeg);
}

// --- What is refused -----------------------------------------------------------------------

#[test]
fn an_image_that_is_not_its_type_is_refused() {
    let all = [
        (ImageKind::Jpeg, clean_jpeg()),
        (ImageKind::Png, clean_png()),
        (ImageKind::Webp, clean_webp()),
        (ImageKind::Gif, clean_gif()),
    ];
    for (kind, _) in &all {
        for (other, bytes) in &all {
            if kind != other {
                assert_eq!(
                    stripped(*kind, bytes),
                    Err(Refused::NotKind),
                    "{kind:?} {other:?}"
                );
            }
        }
        assert_eq!(stripped(*kind, b""), Err(Refused::NotKind));
        assert_eq!(stripped(*kind, b"CANARY"), Err(Refused::NotKind));
    }
    // A TIFF is converted first; it is never stripped as it is.
    assert_eq!(
        stripped(ImageKind::Tiff, b"II\x2a\0"),
        Err(Refused::Unknown)
    );
}

#[test]
fn what_cannot_be_left_out_and_is_not_known_is_refused() {
    let (ihdr, idat, iend) = png_parts();
    let critical = [
        png::SIGNATURE.to_vec(),
        ihdr.clone(),
        png_chunk(b"CnRY", b"?"),
        idat.clone(),
        iend.clone(),
    ]
    .concat();
    assert_eq!(stripped(ImageKind::Png, &critical), Err(Refused::Unknown));

    let jpg = [&[0xFF, 0xD8][..], &segment(0xF0, b"CANARY"), &jpeg_frame()].concat();
    assert_eq!(stripped(ImageKind::Jpeg, &jpg), Err(Refused::Unknown));
    let hierarchical = [&[0xFF, 0xD8][..], &segment(0xDE, b"CANARY"), &jpeg_frame()].concat();
    assert_eq!(
        stripped(ImageKind::Jpeg, &hierarchical),
        Err(Refused::Unknown)
    );

    let frame = [&[0u8; 16][..], &vp8l(), &riff_chunk(b"ABCD", b"CANARY")].concat();
    let animated = webp(&[vp8x(0x02), riff_chunk(b"ANMF", &frame)].concat());
    assert_eq!(stripped(ImageKind::Webp, &animated), Err(Refused::Unknown));
}

#[test]
fn a_damaged_image_is_refused() {
    let (ihdr, idat, iend) = png_parts();
    let mut bad_crc = ihdr.clone();
    bad_crc[20] ^= 1;
    let damaged_pngs = [
        [png::SIGNATURE.to_vec(), bad_crc, idat.clone(), iend.clone()].concat(),
        [png::SIGNATURE.to_vec(), ihdr.clone(), iend.clone()].concat(),
        [
            png::SIGNATURE.to_vec(),
            idat.clone(),
            ihdr.clone(),
            iend.clone(),
        ]
        .concat(),
        [
            png::SIGNATURE.to_vec(),
            ihdr.clone(),
            ihdr.clone(),
            idat.clone(),
            iend.clone(),
        ]
        .concat(),
        [png::SIGNATURE.to_vec(), ihdr.clone(), idat.clone()].concat(),
    ];
    for png in damaged_pngs {
        assert_eq!(stripped(ImageKind::Png, &png), Err(Refused::Damaged));
    }

    let frame = jpeg_frame();
    let no_frame = [&[0xFF, 0xD8][..], &frame[frame.len() - SCAN..]].concat();
    let no_scan = [
        &[0xFF, 0xD8][..],
        &frame[..frame.len() - SCAN],
        &[0xFF, 0xD9],
    ]
    .concat();
    for jpeg in [
        no_frame,
        no_scan,
        vec![0xFF, 0xD8, 0xFF, 0xD9],
        vec![0xFF, 0xD8, 0x00],
    ] {
        assert_eq!(stripped(ImageKind::Jpeg, &jpeg), Err(Refused::Damaged));
    }

    let mut long = clean_webp();
    long[4] += 2;
    let no_image = webp(&vp8x(0));
    let strange_first = webp(&[riff_chunk(b"ABCD", b"x"), vp8l()].concat());
    for webp in [long, no_image, strange_first] {
        assert_eq!(stripped(ImageKind::Webp, &webp), Err(Refused::Damaged));
    }

    let no_image = [gif_head(), vec![0x3B]].concat();
    let strange = [gif_head(), vec![0x99], gif_image(), vec![0x3B]].concat();
    let fat_control = [
        gif_head(),
        vec![0x21, 0xF9, 5, 0, 0, 0, 0, 0, 0],
        gif_image(),
        vec![0x3B],
    ]
    .concat();
    for gif in [no_image, strange, fat_control] {
        assert_eq!(stripped(ImageKind::Gif, &gif), Err(Refused::Damaged));
    }
}

#[test]
fn a_refusal_says_why_in_words() {
    assert_eq!(
        Refused::Damaged.say(ImageKind::Png),
        "The clipboard's PNG is damaged; nothing is attached"
    );
    assert_eq!(
        Refused::NotKind.say(ImageKind::Jpeg),
        "The clipboard's image is not the JPEG it claims to be; nothing is attached"
    );
    assert!(
        Refused::Unknown
            .say(ImageKind::Webp)
            .contains("WebP has a part")
    );
}

// --- Broken input --------------------------------------------------------------------------

/// A small deterministic generator (xorshift), so that a failure can be run again.
struct Noise(u64);

impl Noise {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        usize::try_from(self.next() % n.max(1) as u64).unwrap()
    }
}

/// What a broken image may come to: refused, or an image that strips to itself again.
fn holds(kind: ImageKind, bytes: &[u8]) {
    if let Ok(out) = stripped(kind, bytes) {
        assert_eq!(
            stripped(kind, &out).as_ref(),
            Ok(&out),
            "{kind:?} {bytes:?}"
        );
    }
}

#[test]
fn a_cut_image_is_refused_and_never_panics() {
    let images = cases()
        .into_iter()
        .flat_map(|(kind, dirty, clean)| [(kind, dirty), (kind, clean)]);
    for (kind, bytes) in images {
        let end = bytes.len();
        for len in 0..end {
            let cut = &bytes[..len];
            // An image cut after its end, as in its trailing bytes, is whole.
            if let Ok(out) = stripped(kind, cut) {
                assert!(!contains(&out, b"CANARY"), "{kind:?} cut at {len}");
                holds(kind, cut);
            }
        }
    }
    // Every image cut short of its end marker is refused.
    for (kind, _, clean) in cases() {
        for len in 0..clean.len() {
            assert!(
                stripped(kind, &clean[..len]).is_err(),
                "{kind:?} cut at {len}"
            );
        }
    }
}

#[test]
fn changed_bytes_never_panic() {
    let mut noise = Noise(0x9E37_79B9_7F4A_7C15);
    for (kind, dirty, clean) in cases() {
        for base in [dirty, clean] {
            for _ in 0..3000 {
                let mut bytes = base.clone();
                for _ in 0..=noise.below(3) {
                    let at = noise.below(bytes.len());
                    match noise.below(4) {
                        0 => bytes[at] ^= 1 << noise.below(8),
                        1 => bytes[at] = noise.next() as u8,
                        2 => bytes.insert(at, noise.next() as u8),
                        _ if bytes.len() > 1 => {
                            bytes.remove(at);
                        }
                        _ => {}
                    }
                }
                holds(kind, &bytes);
            }
        }
    }
    // Garbage after each signature.
    for (kind, head) in [
        (ImageKind::Jpeg, vec![0xFF, 0xD8]),
        (ImageKind::Png, png::SIGNATURE.to_vec()),
        (ImageKind::Webp, b"RIFF\xff\xff\xff\xffWEBP".to_vec()),
        (ImageKind::Gif, b"GIF89a".to_vec()),
    ] {
        for _ in 0..2000 {
            let len = noise.below(200);
            let tail: Vec<u8> = (0..len).map(|_| noise.next() as u8).collect();
            holds(kind, &[head.clone(), tail].concat());
        }
    }
}

// --- A decoder's word ----------------------------------------------------------------------

/// On macOS, `sips` reads each stripped image and writes it as PNG, whose IHDR gives its size:
/// the result is still an image, and of the size it was.
#[cfg(target_os = "macos")]
#[test]
fn a_decoder_reads_each_stripped_image_at_its_size() {
    let dir = std::env::temp_dir().canonicalize().unwrap().join(format!(
        "oso-strip-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let images = cases()
        .into_iter()
        .map(|(kind, dirty, _)| (kind, stripped(kind, &dirty).unwrap()))
        .chain(clean());
    for (n, (kind, bytes)) in images.enumerate() {
        let input = dir.join(format!("{n}.{}", kind.extension()));
        let output = dir.join(format!("{n}.out.png"));
        std::fs::write(&input, &bytes).unwrap();
        super::super::convert::convert(&input, &output)
            .unwrap_or_else(|e| panic!("{kind:?} {n}: {e}"));
        let png = std::fs::read(&output).unwrap();
        let size = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().unwrap());
        let expected = if kind == ImageKind::Png {
            (2, 2)
        } else {
            (1, 1)
        };
        assert_eq!((size(16), size(20)), expected, "{kind:?} {n}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
