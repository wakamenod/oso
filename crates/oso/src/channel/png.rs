//! A minimal PNG encoder for pictures of the window: 8-bit RGBA for the dev socket's
//! `screenshot` (ADR 0016) or RGB for the channel's `picture` (ADR 0259), one IDAT chunk,
//! deflate through `miniz_oxide`.
//!
//! Must not depend on: a socket or a protocol; it turns one image into bytes.

use oso_render::Image;

/// The eight bytes every PNG file starts with.
pub const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n'];

/// PNG's color types for RGB and RGBA.
const RGB: u8 = 2;
const RGBA: u8 = 6;

/// The deflate level: fast enough for a full frame, and flat editor colors
/// compress well anyway.
const LEVEL: u8 = 6;

/// Encodes `image` as a PNG file, in RGBA.
#[cfg_attr(
    not(any(feature = "dev", test)),
    expect(dead_code, reason = "the dev socket's screenshot calls it")
)]
pub fn encode(image: &Image) -> Vec<u8> {
    encode_pixels([image.width, image.height], &image.rgba, RGBA)
}

/// Encodes `width` x `height` pixels in 8-bit RGB, rows top to bottom with no padding, as a
/// PNG file.
pub fn encode_rgb(width: u32, height: u32, rgb: &[u8]) -> Vec<u8> {
    encode_pixels([width, height], rgb, RGB)
}

/// Encodes pixels of `color_type`, RGB or RGBA, as a PNG file.
fn encode_pixels([width, height]: [u32; 2], pixels: &[u8], color_type: u8) -> Vec<u8> {
    let channels = if color_type == RGB { 3 } else { 4 };
    let row = width as usize * channels;
    // Each row starts with its filter type; 0 leaves the bytes as they are.
    let mut raw = Vec::with_capacity((row + 1) * height as usize);
    for pixels in pixels.chunks_exact(row.max(1)) {
        raw.push(0);
        raw.extend_from_slice(pixels);
    }
    let compressed = miniz_oxide::deflate::compress_to_vec_zlib(&raw, LEVEL);

    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    // Bit depth 8, the color type, default compression and filter methods, no interlace.
    ihdr.extend_from_slice(&[8, color_type, 0, 0, 0]);

    let mut png = Vec::with_capacity(compressed.len() + 64);
    png.extend_from_slice(&SIGNATURE);
    chunk(&mut png, b"IHDR", &ihdr);
    chunk(&mut png, b"IDAT", &compressed);
    chunk(&mut png, b"IEND", &[]);
    png
}

/// Appends one chunk: length, type, data and the CRC of type and data.
pub fn chunk(png: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    let len = u32::try_from(data.len()).expect("a PNG chunk is smaller than 4 GiB");
    png.extend_from_slice(&len.to_be_bytes());
    png.extend_from_slice(kind);
    png.extend_from_slice(data);
    png.extend_from_slice(&chunk_crc(kind, data).to_be_bytes());
}

/// The CRC a chunk of type `kind` holding `data` ends with.
pub fn chunk_crc(kind: &[u8], data: &[u8]) -> u32 {
    !crc32_update(crc32_update(!0, kind), data)
}

/// CRC-32 (ISO 3309, as PNG uses), one table entry per byte value.
const CRC_TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut n = 0;
    while n < 256 {
        let mut c = n as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 == 1 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
            k += 1;
        }
        table[n] = c;
        n += 1;
    }
    table
};

/// Continues a CRC over `bytes`. Start from `!0` and invert the result.
fn crc32_update(mut crc: u32, bytes: &[u8]) -> u32 {
    for &byte in bytes {
        crc = CRC_TABLE[((crc ^ u32::from(byte)) & 0xFF) as usize] ^ (crc >> 8);
    }
    crc
}

#[cfg(test)]
mod tests {
    use super::{SIGNATURE, crc32_update, encode, encode_rgb};
    use oso_render::Image;

    fn crc32(bytes: &[u8]) -> u32 {
        !crc32_update(!0, bytes)
    }

    /// Splits a PNG into its chunks, checking the signature and every CRC.
    fn chunks(png: &[u8]) -> Vec<([u8; 4], Vec<u8>)> {
        assert_eq!(png[..8], SIGNATURE);
        let mut rest = &png[8..];
        let mut chunks = Vec::new();
        while !rest.is_empty() {
            let len = u32::from_be_bytes(rest[..4].try_into().unwrap()) as usize;
            let kind: [u8; 4] = rest[4..8].try_into().unwrap();
            let data = rest[8..8 + len].to_vec();
            let crc = u32::from_be_bytes(rest[8 + len..12 + len].try_into().unwrap());
            assert_eq!(crc, crc32(&rest[4..8 + len]), "CRC of {kind:?}");
            chunks.push((kind, data));
            rest = &rest[12 + len..];
        }
        chunks
    }

    #[test]
    fn crc32_matches_the_standard_check_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn encodes_header_pixels_and_end() {
        let image = Image {
            width: 2,
            height: 3,
            rgba: (0..24).collect(),
        };
        let chunks = chunks(&encode(&image));
        let kinds: Vec<&[u8; 4]> = chunks.iter().map(|(kind, _)| kind).collect();
        assert_eq!(kinds, [b"IHDR", b"IDAT", b"IEND"]);

        let ihdr = &chunks[0].1;
        assert_eq!(ihdr[..4], 2u32.to_be_bytes());
        assert_eq!(ihdr[4..8], 3u32.to_be_bytes());
        assert_eq!(ihdr[8..], [8, 6, 0, 0, 0]);

        let raw = miniz_oxide::inflate::decompress_to_vec_zlib(&chunks[1].1).unwrap();
        let mut expected = Vec::new();
        for row in image.rgba.chunks(8) {
            expected.push(0);
            expected.extend_from_slice(row);
        }
        assert_eq!(raw, expected);
        assert!(chunks[2].1.is_empty());
    }

    #[test]
    fn encodes_rgb_with_three_bytes_a_pixel() {
        let rgb: Vec<u8> = (0..18).collect();
        let chunks = chunks(&encode_rgb(2, 3, &rgb));
        let ihdr = &chunks[0].1;
        assert_eq!(ihdr[..4], 2u32.to_be_bytes());
        assert_eq!(ihdr[4..8], 3u32.to_be_bytes());
        assert_eq!(ihdr[8..], [8, 2, 0, 0, 0]);
        let raw = miniz_oxide::inflate::decompress_to_vec_zlib(&chunks[1].1).unwrap();
        let mut expected = Vec::new();
        for row in rgb.chunks(6) {
            expected.push(0);
            expected.extend_from_slice(row);
        }
        assert_eq!(raw, expected);
    }

    #[test]
    fn flat_frames_compress_well() {
        let image = Image {
            width: 800,
            height: 600,
            rgba: [13, 13, 18, 255].repeat(800 * 600),
        };
        let png = encode(&image);
        assert!(png.len() < 20_000, "{} bytes", png.len());
    }
}
