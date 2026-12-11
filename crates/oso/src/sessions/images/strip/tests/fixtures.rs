//! The images the stripping tests use: each type built byte by byte, clean, and with every kind
//! of metadata its format carries, each piece holding the word `CANARY`, with what it becomes.
//!
//! Must not depend on: a decoder or an encoder other than oso's own PNG one.

use oso_platform::clipboard::ImageKind;

use super::super::{EXIF_HEADER, Refused, orientation_only, strip};
use crate::channel::png;

/// A TIFF-structured EXIF body: the camera's make, Orientation `turn` if any, and a GPS
/// directory with a latitude and a processing method, little- or big-endian.
pub(in crate::sessions::images) fn exif(turn: Option<u16>, little: bool) -> Vec<u8> {
    let u16b = |v: u16| {
        if little {
            v.to_le_bytes()
        } else {
            v.to_be_bytes()
        }
    };
    let u32b = |v: u32| {
        if little {
            v.to_le_bytes()
        } else {
            v.to_be_bytes()
        }
    };
    let make = b"CANARY-MAKE\0";
    let method = b"CANARY-GPS-35.6895N";
    let entries0: u16 = if turn.is_some() { 3 } else { 2 };
    let ifd0 = 8u32;
    let gps = ifd0 + 2 + 12 * u32::from(entries0) + 4;
    let data = gps + 2 + 12 * 2 + 4;
    let mut out = Vec::new();
    out.extend_from_slice(if little { b"II" } else { b"MM" });
    out.extend_from_slice(&u16b(42));
    out.extend_from_slice(&u32b(ifd0));
    out.extend_from_slice(&u16b(entries0));
    // Make, ASCII, out of line.
    out.extend_from_slice(&u16b(0x010F));
    out.extend_from_slice(&u16b(2));
    out.extend_from_slice(&u32b(make.len() as u32));
    out.extend_from_slice(&u32b(data));
    if let Some(turn) = turn {
        out.extend_from_slice(&u16b(0x0112));
        out.extend_from_slice(&u16b(3));
        out.extend_from_slice(&u32b(1));
        out.extend_from_slice(&u16b(turn));
        out.extend_from_slice(&[0, 0]);
    }
    // The GPS directory's pointer.
    out.extend_from_slice(&u16b(0x8825));
    out.extend_from_slice(&u16b(4));
    out.extend_from_slice(&u32b(1));
    out.extend_from_slice(&u32b(gps));
    out.extend_from_slice(&u32b(0));
    // GPS: latitude's reference inline, the processing method out of line.
    out.extend_from_slice(&u16b(2));
    out.extend_from_slice(&u16b(0x0001));
    out.extend_from_slice(&u16b(2));
    out.extend_from_slice(&u32b(2));
    out.extend_from_slice(b"N\0\0\0");
    out.extend_from_slice(&u16b(0x001B));
    out.extend_from_slice(&u16b(7));
    out.extend_from_slice(&u32b(method.len() as u32));
    out.extend_from_slice(&u32b(data + make.len() as u32));
    out.extend_from_slice(&u32b(0));
    assert_eq!(out.len(), data as usize);
    out.extend_from_slice(make);
    out.extend_from_slice(method);
    out
}

/// A JPEG marker segment.
pub(in crate::sessions::images) fn segment(code: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = vec![0xFF, code];
    out.extend_from_slice(&(u16::try_from(payload.len() + 2).unwrap()).to_be_bytes());
    out.extend_from_slice(payload);
    out
}

/// The length of [`jpeg_frame`]'s end: SOS, the scan's one byte and EOI.
pub(in crate::sessions::images) const SCAN: usize = 13;

/// The frame of a 1x1 grey baseline JPEG, from DQT to EOI: one table, one Huffman code each for
/// DC difference 0 and end of block, so the scan is two zero bits padded with ones.
pub(in crate::sessions::images) fn jpeg_frame() -> Vec<u8> {
    let mut out = segment(0xDB, &[[0u8].as_slice(), &[1; 64]].concat());
    out.extend(segment(0xC0, &[8, 0, 1, 0, 1, 1, 1, 0x11, 0]));
    let mut counts = [0u8; 16];
    counts[0] = 1;
    out.extend(segment(0xC4, &[&[0x00][..], &counts, &[0]].concat()));
    out.extend(segment(0xC4, &[&[0x10][..], &counts, &[0]].concat()));
    out.extend(segment(0xDA, &[1, 1, 0x00, 0, 63, 0]));
    out.push(0x3F);
    out.extend_from_slice(&[0xFF, 0xD9]);
    out
}

/// A 1x1 JPEG with nothing to strip.
pub(in crate::sessions::images) fn clean_jpeg() -> Vec<u8> {
    [&[0xFF, 0xD8][..], &jpeg_frame()].concat()
}

/// The APP1 EXIF a JPEG keeps of Orientation `turn`.
pub(in crate::sessions::images) fn jpeg_orientation(turn: u16) -> Vec<u8> {
    segment(0xE1, &[EXIF_HEADER, &orientation_only(turn)].concat())
}

/// A JPEG with every kind of metadata, and Orientation 6.
pub(in crate::sessions::images) fn dirty_jpeg() -> Vec<u8> {
    let mut out = vec![0xFF, 0xD8];
    // JFIF with a 1x1 thumbnail, then JFXX.
    out.extend(segment(0xE0, b"JFIF\0\x01\x02\0\0\x48\0\x48\x01\x01CAN"));
    out.extend(segment(0xE0, b"JFXX\0\x13CANARY-THUMB"));
    out.extend(segment(0xE1, &[EXIF_HEADER, &exif(Some(6), true)].concat()));
    out.extend(segment(
        0xE1,
        b"http://ns.adobe.com/xap/1.0/\0<x:xmpmeta>CANARY-XMP</x:xmpmeta>",
    ));
    // A second EXIF: only the first's Orientation counts.
    out.extend(segment(
        0xE1,
        &[EXIF_HEADER, &exif(Some(3), false)].concat(),
    ));
    out.extend(segment(0xE2, b"MPF\0CANARY-MPF"));
    out.extend(segment(0xE2, b"FPXR\0CANARY-FLASHPIX"));
    out.extend(segment(0xED, b"Photoshop 3.0\08BIM\x04\x04CANARY-IPTC"));
    out.extend(segment(0xEB, b"JP\0\0CANARY-C2PA"));
    out.extend(segment(0xEF, b"CANARY-APP15"));
    out.extend(segment(0xFE, b"CANARY-COMMENT"));
    // Fill bytes before a marker.
    out.extend_from_slice(&[0xFF, 0xFF]);
    let frame = jpeg_frame();
    let (tables, scan) = frame.split_at(frame.len() - SCAN);
    out.extend_from_slice(tables);
    // A comment between the tables and the scan.
    out.extend(segment(0xFE, b"CANARY-COMMENT-2"));
    out.extend_from_slice(scan);
    out.extend_from_slice(b"CANARY-SECOND-IMAGE");
    out
}

/// What [`dirty_jpeg`] becomes.
pub(in crate::sessions::images) fn stripped_jpeg() -> Vec<u8> {
    let mut out = vec![0xFF, 0xD8];
    out.extend(jpeg_orientation(6));
    let frame = jpeg_frame();
    let (tables, scan) = frame.split_at(frame.len() - SCAN);
    out.extend_from_slice(tables);
    out.extend_from_slice(scan);
    out
}

/// A PNG from oso's own encoder: 2x2, RGB.
pub(in crate::sessions::images) fn clean_png() -> Vec<u8> {
    png::encode_rgb(2, 2, &[10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120])
}

/// [`clean_png`]'s chunks: IHDR, IDAT and IEND, each whole, and the signature before them.
pub(in crate::sessions::images) fn png_parts() -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let png = clean_png();
    let ihdr = png[8..33].to_vec();
    let iend = png[png.len() - 12..].to_vec();
    let idat = png[33..png.len() - 12].to_vec();
    assert_eq!(&ihdr[4..8], b"IHDR");
    assert_eq!(&idat[4..8], b"IDAT");
    assert_eq!(&iend[4..8], b"IEND");
    (ihdr, idat, iend)
}

pub(in crate::sessions::images) fn png_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    png::chunk(&mut out, kind, data);
    out
}

/// A PNG with every kind of metadata, colour chunks to keep, and Orientation 6.
pub(in crate::sessions::images) fn dirty_png() -> Vec<u8> {
    let (ihdr, idat, iend) = png_parts();
    let mut out = png::SIGNATURE.to_vec();
    out.extend(ihdr);
    out.extend(png_chunk(b"iDOT", b"\0\0\0\x02CANARY-IDOT-OFFSETS"));
    out.extend(png_chunk(b"tEXt", b"Comment\0CANARY-TEXT"));
    out.extend(png_chunk(b"zTXt", b"Author\0\0CANARY-ZTXT"));
    out.extend(png_chunk(
        b"iTXt",
        b"XML:com.adobe.xmp\0\0\0\0\0<x:xmpmeta>CANARY-XMP</x:xmpmeta>",
    ));
    out.extend(png_chunk(b"tIME", &[0x07, 0xEA, 12, 11, 9, 30, 0]));
    out.extend(png_chunk(b"eXIf", &exif(Some(6), false)));
    out.extend(png_chunk(b"eXIf", &exif(Some(3), true)));
    out.extend(png_chunk(b"sRGB", &[0]));
    out.extend(png_chunk(b"pHYs", &[0, 0, 0x16, 0x25, 0, 0, 0x16, 0x25, 1]));
    out.extend(png_chunk(b"caBX", b"CANARY-C2PA"));
    out.extend(png_chunk(b"vpAg", b"CANARY-VENDOR"));
    out.extend(idat);
    out.extend(png_chunk(b"tEXt", b"Comment\0CANARY-TEXT-AFTER"));
    out.extend(iend);
    out.extend_from_slice(b"CANARY-TRAILER");
    out
}

/// What [`dirty_png`] becomes.
pub(in crate::sessions::images) fn stripped_png() -> Vec<u8> {
    let (ihdr, idat, iend) = png_parts();
    let mut out = png::SIGNATURE.to_vec();
    out.extend(ihdr);
    out.extend(png_chunk(b"eXIf", &orientation_only(6)));
    out.extend(png_chunk(b"sRGB", &[0]));
    out.extend(png_chunk(b"pHYs", &[0, 0, 0x16, 0x25, 0, 0, 0x16, 0x25, 1]));
    out.extend(idat);
    out.extend(iend);
    out
}

/// A RIFF chunk, padded to an even length.
pub(in crate::sessions::images) fn riff_chunk(fourcc: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = fourcc.to_vec();
    out.extend_from_slice(&u32::try_from(data.len()).unwrap().to_le_bytes());
    out.extend_from_slice(data);
    if data.len() % 2 == 1 {
        out.push(0);
    }
    out
}

/// A WebP file of `chunks`.
pub(in crate::sessions::images) fn webp(chunks: &[u8]) -> Vec<u8> {
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&u32::try_from(chunks.len() + 4).unwrap().to_le_bytes());
    out.extend_from_slice(b"WEBP");
    out.extend_from_slice(chunks);
    out
}

/// A 1x1 lossless image chunk.
pub(in crate::sessions::images) fn vp8l() -> Vec<u8> {
    riff_chunk(
        b"VP8L",
        &[
            0x2F, 0, 0, 0, 0x10, 0x07, 0x10, 0x11, 0x11, 0x88, 0x88, 0xFE, 0x07,
        ],
    )
}

/// VP8X for a 1x1 canvas with `flags`.
pub(in crate::sessions::images) fn vp8x(flags: u8) -> Vec<u8> {
    riff_chunk(b"VP8X", &[flags, 0, 0, 0, 0, 0, 0, 0, 0, 0])
}

/// A simple 1x1 WebP.
pub(in crate::sessions::images) fn clean_webp() -> Vec<u8> {
    webp(&vp8l())
}

/// An extended WebP with EXIF (GPS, Orientation 6), XMP and an unknown chunk.
pub(in crate::sessions::images) fn dirty_webp() -> Vec<u8> {
    let chunks = [
        vp8x(0x08 | 0x04),
        vp8l(),
        riff_chunk(b"EXIF", &[EXIF_HEADER, &exif(Some(6), true)].concat()),
        riff_chunk(b"XMP ", b"<x:xmpmeta>CANARY-XMP</x:xmpmeta>"),
        riff_chunk(b"ABCD", b"CANARY-UNKNOWN"),
    ]
    .concat();
    [webp(&chunks), b"CANARY-TRAILER".to_vec()].concat()
}

/// What [`dirty_webp`] becomes.
pub(in crate::sessions::images) fn stripped_webp() -> Vec<u8> {
    webp(
        &[
            vp8x(0x08),
            vp8l(),
            riff_chunk(b"EXIF", &orientation_only(6)),
        ]
        .concat(),
    )
}

/// The start of a 1x1 GIF89a with a two-colour table.
pub(in crate::sessions::images) fn gif_head() -> Vec<u8> {
    let mut out = b"GIF89a".to_vec();
    out.extend_from_slice(&[1, 0, 1, 0, 0x80, 0, 0]);
    out.extend_from_slice(&[0xFF, 0xFF, 0xFF, 0, 0, 0]);
    out
}

/// A 1x1 image: its descriptor and LZW data.
pub(in crate::sessions::images) fn gif_image() -> Vec<u8> {
    vec![0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, 0x44, 0x01, 0]
}

/// Netscape's loop forever.
pub(in crate::sessions::images) fn gif_loop() -> Vec<u8> {
    [&[0x21, 0xFF, 11][..], b"NETSCAPE2.0", &[3, 1, 0, 0, 0]].concat()
}

/// A Graphic Control Extension: 10 hundredths, no transparency.
pub(in crate::sessions::images) fn gif_control() -> Vec<u8> {
    vec![0x21, 0xF9, 4, 0, 10, 0, 0, 0]
}

/// A 1x1 GIF with nothing to strip.
pub(in crate::sessions::images) fn clean_gif() -> Vec<u8> {
    [gif_head(), gif_image(), vec![0x3B]].concat()
}

/// An animated GIF of two frames with comments, plain text, XMP and other application data.
pub(in crate::sessions::images) fn dirty_gif() -> Vec<u8> {
    let comment = [&[0x21, 0xFE, 14][..], b"CANARY-COMMENT", &[0]].concat();
    let xmp = [
        &[0x21, 0xFF, 11][..],
        b"XMP DataXMP",
        &[16],
        b"<x>CANARY-XMP</x",
        &[0],
    ]
    .concat();
    let text = [&[0x21, 0x01, 12][..], &[0; 12], &[11], b"CANARY-TEXT", &[0]].concat();
    // A loop extension with more in it than the count.
    let fat_loop = [
        &[0x21, 0xFF, 11][..],
        b"NETSCAPE2.0",
        &[3, 1, 0, 0, 6],
        b"CANARY",
        &[0],
    ]
    .concat();
    [
        gif_head(),
        gif_loop(),
        comment,
        xmp,
        gif_control(),
        gif_image(),
        text,
        fat_loop,
        gif_control(),
        gif_image(),
        vec![0x3B],
        b"CANARY-TRAILER".to_vec(),
    ]
    .concat()
}

/// What [`dirty_gif`] becomes.
pub(in crate::sessions::images) fn stripped_gif() -> Vec<u8> {
    [
        gif_head(),
        gif_loop(),
        gif_control(),
        gif_image(),
        gif_control(),
        gif_image(),
        vec![0x3B],
    ]
    .concat()
}

/// Each type with its dirty image and what it becomes.
pub(in crate::sessions::images) fn cases() -> [(ImageKind, Vec<u8>, Vec<u8>); 4] {
    [
        (ImageKind::Jpeg, dirty_jpeg(), stripped_jpeg()),
        (ImageKind::Png, dirty_png(), stripped_png()),
        (ImageKind::Webp, dirty_webp(), stripped_webp()),
        (ImageKind::Gif, dirty_gif(), stripped_gif()),
    ]
}

/// Each type with an image that has nothing to strip.
pub(in crate::sessions::images) fn clean() -> [(ImageKind, Vec<u8>); 5] {
    [
        (ImageKind::Jpeg, clean_jpeg()),
        (ImageKind::Png, clean_png()),
        (ImageKind::Webp, clean_webp()),
        (ImageKind::Webp, webp(&[vp8x(0x10), vp8l()].concat())),
        (ImageKind::Gif, clean_gif()),
    ]
}

pub(in crate::sessions::images) fn stripped(
    kind: ImageKind,
    bytes: &[u8],
) -> Result<Vec<u8>, Refused> {
    strip(kind, bytes).map(|stripped| stripped.to_vec())
}

pub(in crate::sessions::images) fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}
