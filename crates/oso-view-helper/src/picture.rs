//! What the decoders give and how they fail: a picture's header, a decoder's problem, and
//! premultiplied pixels made straight, as the protocol carries them (ADR 0231).
//!
//! Must not depend on: `serve`, `decode` or a decoder; plain data.

/// A picture's size as stored and frames, from its header, and the EXIF orientation it is shown
/// in, 1 to 8: 1 for none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Header {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) frames: u32,
    pub(crate) orientation: u8,
}

/// Why a decoder gave no picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Problem {
    /// The format is not read here.
    Unknown,
    /// It would take more memory than the decoder may.
    Memory,
    /// There is no such frame.
    NoFrame,
    /// The file is damaged or cut short.
    Broken,
}

/// Turns premultiplied RGBA into straight RGBA, in place, as the protocol carries it.
pub(crate) fn demultiply(pixels: &mut [u8]) {
    for pixel in pixels.chunks_exact_mut(4) {
        let alpha = u16::from(pixel[3]);
        if alpha == 0 || alpha == 255 {
            continue;
        }
        for channel in &mut pixel[..3] {
            let straight = (u16::from(*channel) * 255 + alpha / 2) / alpha;
            *channel = u8::try_from(straight.min(255)).unwrap_or(u8::MAX);
        }
    }
}
