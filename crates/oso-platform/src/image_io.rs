//! Decoding a picture through the system's ImageIO, for the formats only it reads here: HEIC,
//! HEIF and TIFF (ADR 0231). On macOS, with the `view-decoders` feature, which only the view
//! helper turns on: it runs inside the helper's sandbox, never in oso's own process.
//!
//! Must not depend on: the window layer, `text` or `image`; it reads bytes and writes pixels.
//!
//! - [`size`] reads the picture's size from its header, turned as its orientation says, before
//!   any pixel is decoded, so a caller refuses one past its bounds at no cost.
//! - [`decode_into`] draws it at the size asked, which is never larger than its own, into the
//!   caller's buffer, through ImageIO's thumbnail path at that size.
//! - [`warm_up`] loads ImageIO's decoders before the sandbox shuts out their files.

use objc2_core_foundation::{
    CFBoolean, CFData, CFDictionary, CFNumber, CFRetained, CFString, CFType, CGFloat, CGPoint,
    CGRect, CGSize,
};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGContext, CGImage, CGImageAlphaInfo,
    CGImageByteOrderInfo, kCGColorSpaceSRGB,
};
use objc2_image_io::{
    CGImageSource, kCGImageSourceCreateThumbnailFromImageAlways,
    kCGImageSourceCreateThumbnailWithTransform, kCGImageSourceShouldCache,
    kCGImageSourceThumbnailMaxPixelSize,
};

/// Loads ImageIO and the list of its decoders, so that their code is in memory before the
/// sandbox shuts out the files they come from.
pub fn warm_up() {
    // SAFETY: takes no argument and returns a new array, released when dropped.
    let _types = unsafe { CGImageSource::type_identifiers() };
}

/// The picture's width and height in pixels, as it shows once turned as its orientation says,
/// read from its header. None if ImageIO does not read it.
pub fn size(encoded: &[u8]) -> Option<(u32, u32)> {
    let source = source(encoded)?;
    // No pixel is decoded or cached for the properties.
    let options = no_cache();
    // SAFETY: `options` maps `CFString` keys to `CFType` values, as ImageIO reads them.
    let properties = unsafe { source.properties_at_index(0, Some(options.as_opaque())) }?;
    // SAFETY: ImageIO's properties map `CFString` keys to `CFType` values.
    let properties = unsafe { properties.cast_unchecked::<CFString, CFType>() };
    let number = |key: &'static str| {
        let value = properties.get(&CFString::from_static_str(key))?;
        let value = value.downcast_ref::<CFNumber>()?.as_i64()?;
        u32::try_from(value).ok()
    };
    let (width, height) = (number("PixelWidth")?, number("PixelHeight")?);
    // Orientations 5 to 8 turn the picture a quarter: its sides swap.
    let turned = number("Orientation").is_some_and(|orientation| (5..=8).contains(&orientation));
    Some(if turned {
        (height, width)
    } else {
        (width, height)
    })
}

/// Draws the picture, turned as its orientation says, at `width` × `height` into `out` as 8-bit
/// RGBA, premultiplied, rows from the top. None if ImageIO does not decode it, or `out` is not
/// `width * height * 4` bytes.
pub fn decode_into(encoded: &[u8], width: u32, height: u32, out: &mut [u8]) -> Option<()> {
    let stride = usize::try_from(width).ok()?.checked_mul(4)?;
    if width == 0
        || height == 0
        || out.len() != stride.checked_mul(usize::try_from(height).ok()?)?
    {
        return None;
    }
    let source = source(encoded)?;
    let image = thumbnail(&source, width.max(height))?;
    // SAFETY: an immutable constant CoreGraphics exports.
    let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))?;
    let info = CGImageAlphaInfo::PremultipliedLast.0 | CGImageByteOrderInfo::Order32Big.0;
    out.fill(0);
    // SAFETY: `out` holds `stride * height` bytes, what a `width` x `height` context of 8-bit
    // RGBA with `stride` bytes a row writes; it outlives the context, dropped at the end of this
    // function before `out` is read.
    let context = unsafe {
        CGBitmapContextCreate(
            out.as_mut_ptr().cast(),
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
    Some(())
}

/// ImageIO's reader of `encoded`, which copies it.
fn source(encoded: &[u8]) -> Option<CFRetained<CGImageSource>> {
    let data = CFData::from_bytes(encoded);
    let options = no_cache();
    // SAFETY: `options` maps `CFString` keys to `CFType` values, as ImageIO reads them.
    unsafe { CGImageSource::with_data(&data, Some(options.as_opaque())) }
}

/// The picture at most `side` pixels on its longer side, turned as its orientation says,
/// decoded from the full picture, never from a smaller one it embeds.
fn thumbnail(source: &CGImageSource, side: u32) -> Option<CFRetained<CGImage>> {
    let side = CFNumber::new_i64(i64::from(side));
    let side: &CFType = &side;
    let yes: &CFType = CFBoolean::new(true);
    // SAFETY: immutable constants ImageIO exports.
    let keys = unsafe {
        [
            kCGImageSourceThumbnailMaxPixelSize,
            kCGImageSourceCreateThumbnailFromImageAlways,
            kCGImageSourceCreateThumbnailWithTransform,
        ]
    };
    let options = CFDictionary::from_slices(&keys, &[side, yes, yes]);
    // SAFETY: `options` maps `CFString` keys to `CFType` values, as ImageIO reads them.
    unsafe { source.thumbnail_at_index(0, Some(options.as_opaque())) }
}

/// Options that keep ImageIO from caching decoded pixels.
fn no_cache() -> CFRetained<CFDictionary<CFString, CFType>> {
    let no: &CFType = CFBoolean::new(false);
    // SAFETY: an immutable constant ImageIO exports.
    let key = unsafe { kCGImageSourceShouldCache };
    CFDictionary::from_slices(&[key], &[no])
}

#[cfg(test)]
mod tests {
    use super::{decode_into, size, warm_up};

    /// A 2 x 1 TIFF, uncompressed RGB: a red pixel, then a blue one. Little-endian, one strip.
    fn tiff() -> Vec<u8> {
        let mut bytes = b"II*\0".to_vec();
        bytes.extend_from_slice(&8u32.to_le_bytes());
        let entries: [(u16, u16, u32, u32); 9] = [
            (256, 3, 1, 2), // width
            (257, 3, 1, 1), // height
            (258, 3, 3, 0), // bits per sample, filled below as an offset
            (259, 3, 1, 1), // no compression
            (262, 3, 1, 2), // RGB
            (273, 4, 1, 0), // strip offset, filled below
            (277, 3, 1, 3), // samples per pixel
            (278, 3, 1, 1), // rows per strip
            (279, 4, 1, 6), // strip bytes
        ];
        let ifd_len = 2 + entries.len() * 12 + 4;
        let bits_at = 8 + ifd_len as u32;
        let pixels_at = bits_at + 6;
        bytes.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        for (tag, kind, count, value) in entries {
            let value = match tag {
                258 => bits_at,
                273 => pixels_at,
                _ => value,
            };
            bytes.extend_from_slice(&tag.to_le_bytes());
            bytes.extend_from_slice(&kind.to_le_bytes());
            bytes.extend_from_slice(&count.to_le_bytes());
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes.extend_from_slice(&0u32.to_le_bytes());
        for _ in 0..3 {
            bytes.extend_from_slice(&8u16.to_le_bytes());
        }
        bytes.extend_from_slice(&[255, 0, 0, 0, 0, 255]);
        bytes
    }

    #[test]
    fn a_tiff_s_size_is_read_and_it_draws_at_its_size() {
        warm_up();
        let tiff = tiff();
        assert_eq!(size(&tiff), Some((2, 1)));
        let mut out = vec![0u8; 8];
        decode_into(&tiff, 2, 1, &mut out).expect("decodes");
        assert_eq!(&out[..4], &[255, 0, 0, 255]);
        assert_eq!(&out[4..], &[0, 0, 255, 255]);
    }

    #[test]
    fn junk_and_a_wrong_buffer_are_refused() {
        assert_eq!(size(b"not a picture"), None);
        let mut out = vec![0u8; 8];
        assert!(decode_into(b"not a picture", 2, 1, &mut out).is_none());
        assert!(decode_into(&tiff(), 2, 1, &mut out[..7]).is_none());
        assert!(decode_into(&tiff(), 0, 1, &mut out).is_none());
    }
}
