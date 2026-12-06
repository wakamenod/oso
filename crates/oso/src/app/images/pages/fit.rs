//! How a window's view of a PDF fits its page (ADR 0231, step 5b-2), as pdf-tools'
//! `pdf-view-display-size` does: the whole page, its width or its height fitted to the window,
//! or a scale `+` and `-` set; the box each asks the helper to draw the page in; and where the
//! page goes in the window, centred across when narrower, as `pdf-view-center-in-window` does.
//!
//! Must not depend on: the host, the viewer or the frame; a fit is plain arithmetic.

use oso_view::limits::{MAP_LEN, MAX_SIDE};

/// The least scale a zoom shows a page at, in device pixels a point.
const MIN_SCALE: f64 = 0.1;

/// How a view fits its page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::app::images) enum Fit {
    /// The whole page, as large as the window takes (`P`), as it first shows.
    Page,
    /// As wide as the window (`W`).
    Width,
    /// As tall as the window (`H`).
    Height,
    /// This many device pixels a point, whatever the window's size (`+`, `-`).
    Scale(f64),
}

impl Fit {
    /// Its name, as agents read it.
    pub(in crate::app::images) const fn name(self) -> &'static str {
        match self {
            Self::Page => "page",
            Self::Width => "width",
            Self::Height => "height",
            Self::Scale(_) => "scale",
        }
    }

    /// Whether the box it asks for follows the window's size.
    pub(super) const fn follows_window(self) -> bool {
        !matches!(self, Self::Scale(_))
    }

    /// The box the helper draws a page of `size` points in, for a text area of `area` device
    /// pixels: the page fitted within it, up or down. A scale needs the page's size.
    pub(super) fn boxed(self, size: Option<(u32, u32)>, area: (u32, u32)) -> Option<(u32, u32)> {
        match self {
            Self::Page => Some(area),
            Self::Width => Some((area.0, MAX_SIDE)),
            Self::Height => Some((MAX_SIDE, area.1)),
            Self::Scale(scale) => size.map(|(width, height)| (at(width, scale), at(height, scale))),
        }
    }
}

/// `points` at `scale`, in whole device pixels, at least one and at most [`MAX_SIDE`].
pub(super) fn at(points: u32, scale: f64) -> u32 {
    let pixels = (f64::from(points) * scale)
        .round()
        .clamp(1.0, f64::from(MAX_SIDE));
    // Clamped above to a whole number from 1 to `MAX_SIDE`.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to 1..=MAX_SIDE"
    )]
    let pixels = pixels as u32;
    pixels
}

/// The scale a page of `points` is shown at after a zoom by `factor`, from `scale`, the one it
/// shows at now; or why not, where the page would draw too small to see or too large to draw.
pub(super) fn zoomed(scale: f64, points: (u32, u32), factor: f64) -> Result<f64, &'static str> {
    let scale = scale * factor;
    if scale < MIN_SCALE {
        return Err("The page cannot be shown smaller");
    }
    let (width, height) = (f64::from(points.0) * scale, f64::from(points.1) * scale);
    #[expect(
        clippy::cast_precision_loss,
        reason = "the mapping's length fits an f64's mantissa"
    )]
    let room = MAP_LEN as f64;
    if width > f64::from(MAX_SIDE) || height > f64::from(MAX_SIDE) || width * height * 4.0 > room {
        return Err("The page is as large as it can be drawn");
    }
    Ok(scale)
}

/// The scale a page of `points` shows at fitted as `fit` says in a text area of `area`, as the
/// helper draws it: as large as its box takes both ways. A zoom starts from it, not from the
/// picture shown, which may be another fit's still.
pub(super) fn scale_in(fit: Fit, points: (u32, u32), area: (u32, u32)) -> Option<f64> {
    if let Fit::Scale(scale) = fit {
        return Some(scale);
    }
    let boxed = fit.boxed(Some(points), area)?;
    let across = f64::from(boxed.0) / f64::from(points.0.max(1));
    let down = f64::from(boxed.1) / f64::from(points.1.max(1));
    Some(across.min(down))
}

/// `size` turned `turns` quarters: its sides swapped if an odd number.
pub(super) const fn turned(size: (u32, u32), turns: u8) -> (u32, u32) {
    if turns % 2 == 1 {
        (size.1, size.0)
    } else {
        size
    }
}

/// `turns` quarters clockwise turned `quarters` more, anticlockwise if negative: 0 to 3.
pub(super) fn turn(turns: u8, quarters: i8) -> u8 {
    let turned = (i16::from(turns) + i16::from(quarters)).rem_euclid(4);
    // From 0 to 3, by `rem_euclid`.
    u8::try_from(turned).unwrap_or(0)
}

/// How far from the text area's top left a page drawn at `size` goes in `area`: centred across
/// where it is narrower, from the top.
pub(super) const fn inset(size: (u32, u32), area: (u32, u32)) -> (u32, u32) {
    (area.0.saturating_sub(size.0) / 2, 0)
}

#[cfg(test)]
mod tests {
    use oso_view::limits::MAX_SIDE;

    use super::{Fit, at, inset, scale_in, zoomed};

    #[test]
    fn each_fit_asks_its_box() {
        let area = (800, 600);
        assert_eq!(Fit::Page.boxed(None, area), Some((800, 600)));
        assert_eq!(Fit::Width.boxed(None, area), Some((800, MAX_SIDE)));
        assert_eq!(Fit::Height.boxed(None, area), Some((MAX_SIDE, 600)));
        assert_eq!(
            Fit::Scale(2.0).boxed(None, area),
            None,
            "a scale needs the size"
        );
        assert_eq!(
            Fit::Scale(2.0).boxed(Some((612, 792)), area),
            Some((1224, 1584)),
            "whatever the window's size"
        );
        assert!(Fit::Page.follows_window() && !Fit::Scale(1.0).follows_window());
    }

    #[test]
    fn a_zoom_goes_from_the_scale_shown_and_stops_at_what_can_be_drawn() {
        let letter = (612, 792);
        let shown = scale_in(Fit::Page, letter, (306, 1000)).unwrap();
        assert!((shown - 0.5).abs() < 1e-9);
        let wide = scale_in(Fit::Width, letter, (1224, 100)).unwrap();
        assert!((wide - 2.0).abs() < 1e-9, "the width alone");
        assert_eq!(scale_in(Fit::Scale(3.0), letter, (1, 1)), Some(3.0));
        let larger = zoomed(shown, letter, 1.1).unwrap();
        assert!((larger - 0.55).abs() < 1e-9);
        assert_eq!(
            Fit::Scale(larger).boxed(Some(letter), (1, 1)),
            Some((337, 436))
        );
        assert_eq!(
            zoomed(0.105, letter, 1.0 / 1.1),
            Err("The page cannot be shown smaller")
        );
        assert_eq!(
            zoomed(20.0, letter, 1.1),
            Err("The page is as large as it can be drawn"),
            "past MAX_SIDE"
        );
        assert_eq!(
            zoomed(5.5, letter, 1.1),
            Err("The page is as large as it can be drawn"),
            "past the mapping"
        );
        assert_eq!(at(1, 1e-9), 1);
    }

    #[test]
    fn a_narrower_page_is_centred_across_from_the_top() {
        assert_eq!(inset((432, 560), (800, 560)), (184, 0));
        assert_eq!(inset((433, 560), (800, 560)), (183, 0));
        assert_eq!(
            inset((900, 1200), (800, 560)),
            (0, 0),
            "a wider page from the left"
        );
    }
}
