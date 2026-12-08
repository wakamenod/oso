//! An icon's plate (ADR 0253, "Icons", Q14): whether an icon reads on the list's background,
//! measured once when it comes, and the picture with a plate behind it when it does not.
//!
//! Must not depend on: the app, CEF or the renderer; pixels and colours in, pixels out.
//!
//! - An icon's pixels are RGBA, 8 bits each, sRGB, premultiplied, row by row from the top, as
//!   CEF gives them and `PaneImage` takes them; at most 64 a side, so 4,096 pixels.
//! - The measure keeps, of the pixels at least half opaque, how many fall in each of [`BINS`]
//!   steps of `ln(L + 0.05)`, `L` their WCAG luminance. Two colours' contrast ratio is the
//!   distance of those logarithms, so whether more than [`SHARE`] percent of them are under
//!   [`RATIO`] with a background is read from the steps alone: a theme change decides again
//!   without the pixels.
//! - The plate is a square with rounded corners, light grey on a dark theme and dark grey on a
//!   light one, the icon at its own pixels in its middle, inset by an eighth of its side.

/// The steps the measure counts the pixels' luminance in.
const BINS: usize = 128;
/// The ratio under which a pixel does not stand out from the background.
const RATIO: f32 = 1.5;
/// The share of the opaque pixels, in percent, past which an icon is put on a plate.
const SHARE: u32 = 60;
/// The least alpha of a pixel the measure counts.
const OPAQUE: u8 = 128;
/// The plate's colour on a dark theme, and on a light one.
const LIGHT_PLATE: [u8; 3] = [0xc8, 0xca, 0xd0];
const DARK_PLATE: [u8; 3] = [0x50, 0x52, 0x5a];

/// The logarithms the steps span: of the darkest colour's `L + 0.05`, and of the lightest's.
const LOW: f32 = -2.995_732_3; // ln(0.05)
const HIGH: f32 = 0.048_790_16; // ln(1.05)

/// What the measure keeps of an icon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app::browser) struct Measure {
    /// The opaque pixels in each step.
    steps: Box<[u16; BINS]>,
    /// The opaque pixels.
    opaque: u32,
}

/// The facts of the theme an icon is drawn in: the list's background and whether it is dark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app::browser) struct Backdrop {
    pub(in crate::app::browser) background: [u8; 3],
    pub(in crate::app::browser) dark: bool,
}

impl Measure {
    /// Measures the `width` x `height` icon `pixels`.
    pub(in crate::app::browser) fn of(width: u32, height: u32, pixels: &[u8]) -> Self {
        let linear = linear_table();
        let mut steps = Box::new([0u16; BINS]);
        let mut opaque = 0;
        let count = usize::try_from(u64::from(width) * u64::from(height)).unwrap_or(0);
        for pixel in pixels.chunks_exact(4).take(count) {
            let alpha = pixel[3];
            if alpha < OPAQUE {
                continue;
            }
            let straight = |c: u8| {
                let c = (u32::from(c) * 255 + u32::from(alpha) / 2) / u32::from(alpha);
                linear[usize::try_from(c.min(255)).unwrap_or(255)]
            };
            let luminance = luminance([straight(pixel[0]), straight(pixel[1]), straight(pixel[2])]);
            let step = &mut steps[step_of(luminance)];
            *step = step.saturating_add(1);
            opaque += 1;
        }
        Self { steps, opaque }
    }

    /// Whether the icon is put on a plate on `background`: more than [`SHARE`] percent of its
    /// opaque pixels have a contrast ratio under [`RATIO`] with it.
    pub(in crate::app::browser) fn needs_plate(&self, background: [u8; 3]) -> bool {
        if self.opaque == 0 {
            return false;
        }
        let linear = linear_table();
        let back = luminance(background.map(|c| linear[usize::from(c)]));
        let at = (back + 0.05).ln();
        let width = (HIGH - LOW) / BINS as f32;
        let near: u32 = (self.steps.iter().enumerate())
            .filter(|(step, _)| {
                let middle = LOW + (*step as f32 + 0.5) * width;
                (middle - at).abs() < RATIO.ln()
            })
            .map(|(_, &count)| u32::from(count))
            .sum();
        near * 100 > self.opaque * SHARE
    }
}

/// The plate's colour on a theme that is `dark`, or light.
pub(in crate::app::browser) fn plate_colour(dark: bool) -> [u8; 3] {
    if dark { LIGHT_PLATE } else { DARK_PLATE }
}

/// The `width` x `height` icon `pixels` on a plate of `colour`: its side and its pixels. The
/// plate's side is the icon's longer side and an eighth of it on each side; the icon is in
/// its middle, at its own pixels.
pub(in crate::app::browser) fn baked(
    width: u32,
    height: u32,
    pixels: &[u8],
    colour: [u8; 3],
) -> (u32, Vec<u8>) {
    let longer = width.max(height);
    let inset = longer.div_ceil(8);
    let side = longer + 2 * inset;
    let edge = usize::try_from(side).unwrap_or(0);
    let mut out = vec![0u8; edge * edge * 4];
    let radius = side as f32 / 6.0;
    for y in 0..edge {
        for x in 0..edge {
            let cover = corner_cover(x as f32 + 0.5, y as f32 + 0.5, side as f32, radius);
            let at = (y * edge + x) * 4;
            for (c, &value) in colour.iter().enumerate() {
                out[at + c] = scaled(value, cover);
            }
            out[at + 3] = scaled(255, cover);
        }
    }
    let (left, top) = (inset + (longer - width) / 2, inset + (longer - height) / 2);
    let (width, height) = (
        usize::try_from(width).unwrap_or(0),
        usize::try_from(height).unwrap_or(0),
    );
    let (left, top) = (
        usize::try_from(left).unwrap_or(0),
        usize::try_from(top).unwrap_or(0),
    );
    for y in 0..height {
        for x in 0..width {
            let from = (y * width + x) * 4;
            let Some(icon) = pixels.get(from..from + 4) else {
                continue;
            };
            let at = ((top + y) * edge + left + x) * 4;
            // An icon's pixel over the plate's, both premultiplied.
            let under = 255 - u32::from(icon[3]);
            for c in 0..4 {
                let below = u32::from(out[at + c]) * under / 255;
                out[at + c] = u8::try_from((u32::from(icon[c]) + below).min(255)).unwrap_or(255);
            }
        }
    }
    (side, out)
}

/// How much of the pixel whose middle is at `x`, `y` the plate of `side` with corners of
/// `radius` covers, from 0 to 1.
fn corner_cover(x: f32, y: f32, side: f32, radius: f32) -> f32 {
    let out_of = |at: f32| (radius - at).max(at - (side - radius)).max(0.0);
    let (dx, dy) = (out_of(x), out_of(y));
    if dx == 0.0 || dy == 0.0 {
        return 1.0;
    }
    (radius - dx.hypot(dy) + 0.5).clamp(0.0, 1.0)
}

/// `value` times `cover`, rounded.
fn scaled(value: u8, cover: f32) -> u8 {
    // At most 255: `cover` is at most 1.
    (f32::from(value) * cover).round() as u8
}

/// The step of the luminance `luminance`.
fn step_of(luminance: f32) -> usize {
    let at = ((luminance + 0.05).ln() - LOW) / (HIGH - LOW) * BINS as f32;
    // In 0..BINS once clamped.
    (at.max(0.0) as usize).min(BINS - 1)
}

/// WCAG's relative luminance of a linear colour.
fn luminance([r, g, b]: [f32; 3]) -> f32 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// Each sRGB byte's value in linear light.
fn linear_table() -> [f32; 256] {
    std::array::from_fn(|byte| {
        let value = byte as f32 / 255.0;
        if value <= 0.040_45 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    })
}

#[cfg(test)]
#[path = "plate_tests.rs"]
mod tests;
