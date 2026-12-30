//! The faint circle under the finger on a device (ADR 0357, step 3): a small picture of its own
//! over the device's, a grey that the screen shows through, with a light ring and a thin dark
//! line around that, so that it is seen on a light screen and on a dark one.
//!
//! Must not depend on: `text_pane` or `grid_pane`, `paint`, or where the finger comes from.

use oso_core::frame::CellRect;

use crate::pane::{DeviceFrame, ImageView, PaneImage, Placement, Shown};
use crate::scene::Draws;
use crate::scene::image_pane::draw_image;
use crate::text::Layout;
use crate::theme::{decode, encode};

/// Its number among the pictures, which no other has.
const ID: u64 = u64::MAX;

/// Its width, as a part of the screen's short side: a phone's, and a tablet's, whose screen is
/// twice as wide for the same finger.
const PHONE: f32 = 0.16;
const TABLET: f32 = 0.08;
/// How wide its ring is, as a part of it.
const RING: f32 = 0.033;

/// The colours, in sRGB, and how much of what is under them they cover.
const FILL: ([u8; 3], f32) = ([0x8b, 0x93, 0xa8], 0.33);
const LIGHT: ([u8; 3], f32) = ([0xff, 0xff, 0xff], 0.85);
const DARK: ([u8; 3], f32) = ([0x5b, 0x61, 0x75], 0.5);

/// Draws it at `at`, in pixels from the pane's top left, over the device in `frame`.
pub(super) fn draw_finger(
    draws: &mut Draws,
    at: [u32; 2],
    frame: DeviceFrame,
    (layout, region): (&Layout, CellRect),
) {
    let side = side(frame);
    // Half of it may be past the pane's edge, where it is cut.
    let place = |at: u32| (at.saturating_sub(side / 2), (side / 2).saturating_sub(at));
    let ([left, top], [cut_left, cut_top]) = {
        let ((left, cut_left), (top, cut_top)) = (place(at[0]), place(at[1]));
        ([left, top], [cut_left, cut_top])
    };
    let image = PaneImage {
        id: ID,
        version: side.into(),
        keep: false,
        width: side,
        height: side,
        pixels: pixels(side).into(),
    };
    let shown = Shown {
        width: side,
        height: side,
        scroll: (cut_left, cut_top),
        turns: 0,
        flipped: false,
        inset: (left, top),
    };
    let view = ImageView {
        image: &image,
        dim: false,
        placement: Placement::Shown(shown),
        marks: &[],
        recolour: None,
    };
    draw_image(draws, &view, layout, region);
}

/// The side of its picture, in pixels, which is even.
fn side(frame: DeviceFrame) -> u32 {
    let [_, _, width, height] = frame.screen;
    let (short, long) = (width.min(height), width.max(height));
    // As `DeviceFrame::radius` tells them apart.
    let part = if f64::from(long) > 1.6 * f64::from(short) {
        PHONE
    } else {
        TABLET
    };
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "a part of a side within a pane"
    )]
    let half = (short as f32 * part / 2.0).round() as u32;
    // With room for the line around it.
    2 * (half.max(3) + 1)
}

/// Its picture, `side` pixels wide and high: red, green, blue and alpha, premultiplied in linear
/// light, as every picture here.
fn pixels(side: u32) -> Vec<u8> {
    #[expect(
        clippy::cast_precision_loss,
        reason = "a small picture's side fits an f32's mantissa"
    )]
    let place = |at: u32| at as f32 + 0.5 - side as f32 / 2.0;
    let radius = place(side) - 1.5;
    let ring = (2.0 * radius * RING).max(1.0);
    let mut pixels = Vec::with_capacity(side as usize * side as usize * 4);
    for y in 0..side {
        for x in 0..side {
            let from_middle = place(x).hypot(place(y));
            // How much of the pixel is within this far of the middle.
            let within = |edge: f32| (edge - from_middle + 0.5).clamp(0.0, 1.0);
            let (inner, outer) = (within(radius - ring), within(radius));
            let mut over = [0.0; 4];
            for ((colour, covers), part) in [
                (DARK, within(radius + 1.0) - outer),
                (FILL, outer),
                (LIGHT, outer - inner),
            ] {
                let alpha = covers * part;
                for (under, value) in over.iter_mut().zip(colour) {
                    *under = *under * (1.0 - alpha) + decode(f32::from(value) / 255.0) * alpha;
                }
                over[3] = over[3] * (1.0 - alpha) + alpha;
            }
            let [r, g, b, alpha] = over;
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "from 0 to 255"
            )]
            pixels.extend(
                [encode(r), encode(g), encode(b), alpha].map(|value| (value * 255.0).round() as u8),
            );
        }
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::{pixels, side};
    use crate::pane::DeviceFrame;

    fn alpha(side: u32, x: u32, y: u32) -> u8 {
        pixels(side)[((y * side + x) * 4 + 3) as usize]
    }

    #[test]
    fn it_is_faint_inside_with_a_ring_and_nothing_at_its_corners() {
        let side = side(DeviceFrame {
            screen: [0, 0, 488, 1072],
        });
        assert_eq!(side, 80);
        let middle = alpha(side, 40, 40);
        assert!((80..90).contains(&middle), "{middle}");
        let ring = alpha(side, 2, 40);
        assert!(ring > 200, "{ring}");
        assert_eq!(alpha(side, 0, 0), 0);
        let upright = pixels(side);
        let alphas: Vec<u8> = upright.chunks_exact(4).map(|pixel| pixel[3]).collect();
        let turned: Vec<u8> = (0..side)
            .flat_map(|y| (0..side).map(move |x| (x, y)))
            .map(|(x, y)| alphas[(x * side + y) as usize])
            .collect();
        assert!(alphas == turned, "round");
    }

    #[test]
    fn it_is_the_same_on_a_turned_phone_and_smaller_on_a_tablet() {
        let of = |width, height| {
            side(DeviceFrame {
                screen: [0, 0, width, height],
            })
        };
        assert_eq!(of(400, 870), of(870, 400));
        assert!(of(820, 1180) < of(820, 1780));
        assert_eq!(of(1, 2), 8, "never nothing");
    }
}
