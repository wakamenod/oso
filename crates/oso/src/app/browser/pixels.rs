//! Pixels and points for a page's view (ADR 0206): a window's text in whole pixels, and a
//! length in pixels as points at the window's scale, which CEF's views take.
//!
//! Must not depend on: CEF or how a frame is drawn; these are plain sums.

/// A length in pixels as whole pixels, none if below zero.
pub(super) fn whole_pixels(length: f32) -> u32 {
    // Lengths of a window's text fit in `u32` with room to spare.
    let whole = length.max(0.0).round();
    if whole >= 4_294_967_295.0 {
        u32::MAX
    } else {
        // Checked above: whole, not negative and below `u32::MAX`.
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "checked above"
        )]
        let whole = whole as u32;
        whole
    }
}

/// `pixels` in points at `scale`.
pub(super) fn points(pixels: u32, scale: f64) -> u32 {
    let points = (f64::from(pixels) / scale.max(1.0)).round();
    // Fewer points than pixels, so it fits.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "not more than `pixels`, not negative"
    )]
    let points = points as u32;
    points
}

#[cfg(test)]
mod tests {
    use super::{points, whole_pixels};

    #[test]
    fn pixels_are_whole_and_points_are_scaled() {
        assert_eq!(whole_pixels(-3.0), 0);
        assert_eq!(whole_pixels(12.6), 13);
        assert_eq!(whole_pixels(f32::MAX), u32::MAX);
        assert_eq!(points(1600, 2.0), 800);
        assert_eq!(points(801, 1.0), 801);
    }
}
