//! The bounds on what the view helper reads and returns (ADR 0231, "Limits"), which oso and
//! the helper both check: the helper before it decodes, oso on each reply.
//!
//! Must not depend on: `message` or `channel`; plain numbers.

use std::time::Duration;

/// The longest side of a picture, in pixels, read from its header before anything is decoded.
pub const MAX_SIDE: u32 = 16384;

/// The most pixels a picture may have, read from its header.
pub const MAX_PIXELS: u64 = 100_000_000;

/// The bytes of the mapping the pixels come back in: 64 MiB, the most a reply holds.
pub const MAP_LEN: usize = 64 << 20;

/// The most frames of an animation read; past this only the first frame shows.
pub const MAX_FRAMES: u32 = 1000;

/// The most bytes an animation's frames may take in all; past this only the first shows.
pub const MAX_ANIMATION_BYTES: u64 = 512 << 20;

/// What the helper's decoders may allocate in all (`image::Limits`).
pub const DECODER_MEMORY: u64 = 1 << 30;

/// The helper's memory past which oso kills it.
pub const KILL_MEMORY: u64 = 3 << 29;

/// How long one request may take before oso kills the helper and starts it again.
pub const REQUEST_TIME: Duration = Duration::from_secs(5);

/// The largest image file decoded; a larger one shows its bytes.
pub const MAX_IMAGE_FILE: u64 = 256 << 20;

/// Bytes per pixel of a reply: 8-bit RGBA.
pub const BYTES_PER_PIXEL: u64 = 4;

/// Whether a picture of `width` × `height` pixels, as its header says, may be decoded: no side
/// 0 or past [`MAX_SIDE`], and at most [`MAX_PIXELS`] in all.
pub fn allowed(width: u32, height: u32) -> bool {
    width > 0
        && height > 0
        && width <= MAX_SIDE
        && height <= MAX_SIDE
        && u64::from(width) * u64::from(height) <= MAX_PIXELS
}

/// The size a picture of `width` × `height` comes back at: scaled down, never up, to fit
/// `max_width` × `max_height` and [`MAP_LEN`] bytes of RGBA, keeping its shape as nearly as
/// whole pixels can, and at least 1 × 1. A max of 0 counts as 1.
pub fn fit(width: u32, height: u32, max_width: u32, max_height: u32) -> (u32, u32) {
    let (width, height) = (width.max(1), height.max(1));
    let (max_width, max_height) = (max_width.max(1), max_height.max(1));
    let pixels = u64::from(width) * u64::from(height);
    let most = MAP_LEN as u64 / BYTES_PER_PIXEL;
    let scale = (f64::from(max_width) / f64::from(width))
        .min(f64::from(max_height) / f64::from(height))
        .min((most as f64 / pixels as f64).sqrt())
        .min(1.0);
    if scale >= 1.0 {
        return (width, height);
    }
    let side = |length: u32, most: u32| {
        // Floored, so that the result stays inside every bound.
        let scaled = (f64::from(length) * scale).floor();
        (scaled as u32).clamp(1, most)
    };
    let (mut fitted_width, mut fitted_height) = (side(width, max_width), side(height, max_height));
    // Rounding can leave the bytes a pixel over: take rows off until they fit.
    while u64::from(fitted_width) * u64::from(fitted_height) > most && fitted_height > 1 {
        fitted_height -= 1;
    }
    while u64::from(fitted_width) * u64::from(fitted_height) > most && fitted_width > 1 {
        fitted_width -= 1;
    }
    (fitted_width, fitted_height)
}

/// The bytes of RGBA a picture of `width` × `height` takes, if they fit in [`MAP_LEN`].
pub fn rgba_len(width: u32, height: u32) -> Option<usize> {
    // A reply's size is read from the peer: up to `u32::MAX` a side, past what `u64` holds
    // times 4.
    let len = (u64::from(width) * u64::from(height)).checked_mul(BYTES_PER_PIXEL)?;
    usize::try_from(len).ok().filter(|&len| len <= MAP_LEN)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::{MAP_LEN, MAX_SIDE, allowed, fit, rgba_len};

    #[test]
    fn a_header_past_a_bound_is_not_decoded() {
        assert!(allowed(1, 1));
        assert!(allowed(MAX_SIDE, 6000));
        assert!(!allowed(0, 10));
        assert!(
            !allowed(100_000, 100_000),
            "the tiny file that claims a huge size"
        );
        assert!(!allowed(MAX_SIDE + 1, 1));
        assert!(!allowed(MAX_SIDE, MAX_SIDE), "268 megapixels");
    }

    #[test]
    fn a_picture_is_scaled_down_to_fit_and_never_up() {
        assert_eq!(fit(100, 50, 1000, 1000), (100, 50));
        assert_eq!(fit(2000, 1000, 1000, 1000), (1000, 500));
        assert_eq!(fit(1000, 4000, 1000, 1000), (250, 1000));
        // 8192 × 8192 is 256 MiB of RGBA: it comes back at 64 MiB at most.
        let (width, height) = fit(8192, 8192, MAX_SIDE, MAX_SIDE);
        assert_eq!((width, height), (4096, 4096));
        assert_eq!(rgba_len(width, height), Some(MAP_LEN));
        assert_eq!(fit(10_000, 1, 1, 1), (1, 1));
    }

    #[test]
    fn any_size_a_peer_claims_gives_a_length_or_none() {
        assert_eq!(rgba_len(u32::MAX, u32::MAX), None);
        assert_eq!(rgba_len(1, 1), Some(4));
    }

    proptest! {
        #[test]
        fn what_fit_gives_stays_inside_every_bound(
            width in 1u32..=MAX_SIDE,
            height in 1u32..=MAX_SIDE,
            max_width in 0u32..=MAX_SIDE,
            max_height in 0u32..=MAX_SIDE,
        ) {
            let (fitted_width, fitted_height) = fit(width, height, max_width, max_height);
            prop_assert!(fitted_width >= 1 && fitted_height >= 1);
            prop_assert!(fitted_width <= width && fitted_height <= height);
            prop_assert!(fitted_width <= max_width.max(1) && fitted_height <= max_height.max(1));
            prop_assert!(rgba_len(fitted_width, fitted_height).is_some());
        }
    }
}
