//! Decoding a picture into pixels with the system's own decoders (ADR 0206, B3c): a web page's
//! snapshot, which CEF gives as JPEG or PNG, made RGBA for oso's renderer to draw. On macOS,
//! with the `browser` feature, through CoreGraphics.
//!
//! Must not depend on: the window layer or `text`.
//!
//! - The picture is a site's pixels, encoded by Chromium. Its size is read before any pixel is
//!   decoded, and a picture past the caller's bounds is refused, so a large one costs no
//!   memory.
//! - It runs on any thread: CoreGraphics' decoders and bitmap contexts are thread-safe.

use objc2_core_foundation::{CFData, CGFloat, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorRenderingIntent, CGColorSpace, CGContext, CGDataProvider,
    CGImage, CGImageAlphaInfo, CGImageByteOrderInfo, kCGColorSpaceSRGB,
};

/// A decoded picture: `width` x `height` pixels, RGBA, 8 bits each, in sRGB, premultiplied, row
/// by row from the top.
pub struct Rgba {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// The pixels of `encoded`, a JPEG or a PNG, if it decodes and is at most `max_width` x
/// `max_height`.
pub fn decode(encoded: &[u8], max_width: u32, max_height: u32) -> Option<Rgba> {
    let data = CFData::from_bytes(encoded);
    let provider = CGDataProvider::with_cf_data(Some(&data))?;
    let intent = CGColorRenderingIntent::RenderingIntentDefault;
    let image = if encoded.starts_with(b"\xff\xd8\xff") {
        // SAFETY: a null decode array, which CoreGraphics takes as none.
        unsafe {
            CGImage::with_jpeg_data_provider(Some(&provider), std::ptr::null(), false, intent)
        }
    } else if encoded.starts_with(b"\x89PNG\r\n\x1a\n") {
        // SAFETY: as above.
        unsafe { CGImage::with_png_data_provider(Some(&provider), std::ptr::null(), false, intent) }
    } else {
        None
    }?;
    let width = u32::try_from(CGImage::width(Some(&image))).ok()?;
    let height = u32::try_from(CGImage::height(Some(&image))).ok()?;
    if width == 0 || height == 0 || width > max_width || height > max_height {
        return None;
    }
    let stride = usize::try_from(width).ok()?.checked_mul(4)?;
    let mut pixels = vec![0u8; stride.checked_mul(usize::try_from(height).ok()?)?];
    // SAFETY: an immutable constant CoreGraphics exports.
    let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))?;
    let info = CGImageAlphaInfo::PremultipliedLast.0 | CGImageByteOrderInfo::Order32Big.0;
    {
        // SAFETY: `pixels` holds `stride * height` bytes, what a `width` x `height` context of
        // 8-bit RGBA with `stride` bytes a row writes; it outlives the context, dropped at the
        // end of this block before `pixels` is read.
        let context = unsafe {
            CGBitmapContextCreate(
                pixels.as_mut_ptr().cast(),
                width as usize,
                height as usize,
                8,
                stride,
                Some(&space),
                info,
            )
        }?;
        let rect = CGRect::new(
            CGPoint::new(0.0, 0.0),
            CGSize::new(CGFloat::from(width), CGFloat::from(height)),
        );
        CGContext::draw_image(Some(&context), rect, Some(&image));
    }
    Some(Rgba {
        width,
        height,
        pixels,
    })
}

#[cfg(test)]
mod tests {
    use super::decode;

    /// A 2 x 1 PNG: a red pixel, then a blue one.
    const PNG: &[u8] = &[
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x7b,
        0x40, 0xe8, 0xdd, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8,
        0xcf, 0x00, 0x04, 0xff, 0x01, 0x07, 0x00, 0x01, 0xff, 0xe2, 0x23, 0x9e, 0x59, 0x00, 0x00,
        0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];

    #[test]
    fn a_png_decodes_into_rgba_rows_and_a_bound_or_junk_refuses_it() {
        let decoded = decode(PNG, 2, 1).expect("decodes");
        assert_eq!((decoded.width, decoded.height), (2, 1));
        assert_eq!(&decoded.pixels[..4], &[255, 0, 0, 255]);
        assert_eq!(&decoded.pixels[4..], &[0, 0, 255, 255]);
        assert!(decode(PNG, 1, 1).is_none(), "wider than the bound");
        assert!(decode(b"not a picture", 100, 100).is_none());
        assert!(decode(&PNG[..20], 100, 100).is_none(), "cut short");
    }
}
