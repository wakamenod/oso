//! PNG, JPEG, GIF, WebP and BMP through the `image` crate, in Rust (ADR 0231): sizes from the
//! header first, with a JPEG's EXIF orientation, then a frame decoded as stored, within the
//! decoder's memory limit and scaled down. oso turns it as the orientation says.
//!
//! Must not depend on: `serve`, `decode`, `vector` or `system`.

use std::io::{BufRead, Cursor, Seek};

use image::codecs::gif::GifDecoder;
use image::codecs::webp::WebPDecoder;
use image::imageops::{self, FilterType};
use image::metadata::Orientation;
use image::{
    AnimationDecoder, DynamicImage, Frame, Frames, ImageDecoder, ImageError, ImageFormat,
    ImageReader, Limits, RgbaImage,
};
use oso_view::limits::{
    BYTES_PER_PIXEL, DECODER_MEMORY, MAX_ANIMATION_BYTES, MAX_FRAMES, MAX_SIDE,
};
use oso_view::message::Format;

use crate::picture::{Header, Problem};
use crate::profile;

/// The size and frames of `bytes`, which hold `format`, from the header. An animation's frames
/// are counted only up to the limits: past [`MAX_FRAMES`] frames, or [`MAX_ANIMATION_BYTES`] of
/// them, it counts as one, and only its first frame shows.
pub(crate) fn header(bytes: &[u8], format: Format) -> Result<Header, Problem> {
    let mut reader = ImageReader::with_format(Cursor::new(bytes), image_format(format));
    // Only the memory bound here: a size past the sides is read, for the refusal to name it.
    reader.limits(header_limits());
    let (width, height) = reader.into_dimensions().map_err(problem)?;
    let frames = if oso_view::limits::allowed(width, height) {
        frames(bytes, format, (width, height))
    } else {
        1
    };
    Ok(Header {
        width,
        height,
        frames,
        orientation: orientation(bytes, format),
    })
}

/// The EXIF orientation `bytes` say they are shown in, 1 to 8: only a JPEG's, as Emacs reads
/// only a JPEG's, and 1 for none or one that cannot be read, as Emacs ignores it then.
fn orientation(bytes: &[u8], format: Format) -> u8 {
    if format != Format::Jpeg {
        return 1;
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), ImageFormat::Jpeg);
    reader.limits(header_limits());
    reader
        .into_decoder()
        .and_then(|mut decoder| decoder.orientation())
        .map_or(1, Orientation::to_exif)
}

/// Decodes frame `frame` of `bytes`, which hold `format`, at `width` × `height` into `out`,
/// which holds exactly that much RGBA. A still's colours become sRGB if it has a profile; an
/// animation's stay as they are. Gives the frame's delay in milliseconds, 0 for a still.
pub(crate) fn decode(
    bytes: &[u8],
    format: Format,
    frame: u32,
    (width, height): (u32, u32),
    out: &mut [u8],
) -> Result<u32, Problem> {
    if frame == 0 && animation(Cursor::new(bytes), format).is_none() {
        let mut reader = ImageReader::with_format(Cursor::new(bytes), image_format(format));
        reader.limits(limits());
        let mut decoder = reader.into_decoder().map_err(problem)?;
        let colours = decoder.icc_profile().ok().flatten();
        // As the reader's own `decode` does: the picture itself counts too.
        let mut limits = limits();
        limits.reserve(decoder.total_bytes()).map_err(problem)?;
        decoder.set_limits(limits).map_err(problem)?;
        let image = DynamicImage::from_decoder(decoder).map_err(problem)?;
        scale_into(&image.into_rgba8(), (width, height), out)?;
        if let Some(colours) = colours {
            profile::to_srgb(&colours, out);
        }
        return Ok(0);
    }
    let frames = animation(Cursor::new(bytes), format).ok_or(Problem::NoFrame)?;
    let index = usize::try_from(frame).map_err(|_| Problem::NoFrame)?;
    if frame >= MAX_FRAMES {
        return Err(Problem::NoFrame);
    }
    let found = frames.into_iter().nth(index).ok_or(Problem::NoFrame)?;
    let found = found.map_err(problem)?;
    let delay = delay_ms(&found);
    scale_into(&found.into_buffer(), (width, height), out)?;
    Ok(delay)
}

/// How long `frame` shows, in milliseconds, as its file says; 0 for no delay.
pub(crate) fn delay_ms(frame: &Frame) -> u32 {
    let (numerator, denominator) = frame.delay().numer_denom_ms();
    numerator.checked_div(denominator).unwrap_or(0)
}

/// `image` scaled to `width` × `height` into `out`, which holds exactly that much RGBA.
pub(crate) fn scale_into(
    image: &RgbaImage,
    (width, height): (u32, u32),
    out: &mut [u8],
) -> Result<(), Problem> {
    let scaled;
    let raw = if image.dimensions() == (width, height) {
        image
    } else {
        scaled = imageops::resize(image, width, height, FilterType::Triangle);
        &scaled
    };
    if raw.as_raw().len() != out.len() {
        return Err(Problem::Memory);
    }
    out.copy_from_slice(raw.as_raw());
    Ok(())
}

/// How many frames show: those of an animation within the limits, else 1.
fn frames(bytes: &[u8], format: Format, (width, height): (u32, u32)) -> u32 {
    let Some(frames) = animation(Cursor::new(bytes), format) else {
        return 1;
    };
    let per_frame = u64::from(width) * u64::from(height) * BYTES_PER_PIXEL;
    let mut count: u32 = 0;
    for frame in frames {
        if frame.is_err() {
            break;
        }
        count += 1;
        if count > MAX_FRAMES || u64::from(count) * per_frame > MAX_ANIMATION_BYTES {
            return 1;
        }
    }
    count.max(1)
}

/// The frames `reader` holds if it holds an animated GIF or WebP, decoded within the limits.
pub(crate) fn animation<'a, R: BufRead + Seek + 'a>(
    reader: R,
    format: Format,
) -> Option<Frames<'a>> {
    match format {
        Format::Gif => {
            let mut decoder = GifDecoder::new(reader).ok()?;
            decoder.set_limits(limits()).ok()?;
            Some(decoder.into_frames())
        }
        Format::Webp => {
            let mut decoder = WebPDecoder::new(reader).ok()?;
            if !decoder.has_animation() {
                return None;
            }
            decoder.set_limits(limits()).ok()?;
            Some(decoder.into_frames())
        }
        _ => None,
    }
}

/// The decoder's bounds: no side past [`MAX_SIDE`], and at most [`DECODER_MEMORY`] at once.
fn limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(DECODER_MEMORY);
    limits
}

/// The bounds while only a header is read: memory alone.
fn header_limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_alloc = Some(DECODER_MEMORY);
    limits
}

fn image_format(format: Format) -> ImageFormat {
    match format {
        Format::Png => ImageFormat::Png,
        Format::Jpeg => ImageFormat::Jpeg,
        Format::Gif => ImageFormat::Gif,
        Format::Webp => ImageFormat::WebP,
        // Only the formats above reach here; BMP stands for any other.
        Format::Bmp | Format::Svg | Format::Heic | Format::Tiff | Format::Pdf => ImageFormat::Bmp,
    }
}

pub(crate) fn problem(error: ImageError) -> Problem {
    match error {
        ImageError::Limits(_) => Problem::Memory,
        ImageError::Unsupported(_) => Problem::Unknown,
        _ => Problem::Broken,
    }
}
