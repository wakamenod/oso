//! A device's screen in its frame (ADR 0357): the picture, or an empty dark screen with words, in
//! an even black band with a thin grey line around it, the same for every device; and room for a ring
//! around that, which shows while what is typed goes to the device (step 4).
//!
//! Must not depend on: `atlas`, `cells`, `grid`, `rows`, `scene`, `shape`, `text` or the
//! GPU, but for the type of a frame it holds.

use super::{PaneImage, Span};
use crate::live::LiveImage;

/// The band around the screen, and the line around the band, as parts of the screen's short side.
const BAND: f32 = 0.035;
const LINE: f32 = 0.006;
/// The ring outside the line, for which there is always room, so that nothing moves as it shows.
const RING: f32 = 0.018;
/// The radius of a phone's corners that are almost square, as a part of the same.
const NEAR_SQUARE: f32 = 0.04;

/// What [`PaneContent::Device`](super::PaneContent::Device) shows.
pub struct DeviceView<'a> {
    pub frame: DeviceFrame,
    /// Whether a phone's corners are almost square: an Android emulator's picture goes to its very
    /// corners, and round ones would cut what is there (ADR 0380). A tablet's are a tablet's.
    pub near_square: bool,
    /// What is on the screen, drawn as large as it; `None` for an empty dark one.
    pub image: Option<&'a Picture>,
    /// Where a finger is on the picture, in pixels from the pane's top left: a faint circle goes
    /// there.
    pub finger: Option<[u32; 2]>,
    /// Whether what is typed goes to it: an orange ring is around its frame.
    pub ring: bool,
    /// Rows over the screen, from the pane's top row and first column, in light colours whatever
    /// the theme: a [`Face::Key`](super::Face::Key)'s in blue, any other's in grey.
    pub words: &'a [&'a [Span<'a>]],
    /// Hint letters over the picture (step 5), and the left upper corner of each one's box, in pixels
    /// from the pane's top left. Printable ASCII, in the colours of a web page's.
    pub letters: &'a [([u32; 2], String)],
    /// What an agent acted on just now (step 8): its left, top, width and height, in pixels from the
    /// pane's top left. An orange frame with the word `agent` is around it.
    pub agent: Option<[u32; 4]>,
}

/// A picture as it goes to the GPU: one that stays as it is, or a frame of one that moves. The
/// renderer writes a newer frame over the last one of its picture and size, so that a picture
/// that moves makes no texture a frame, and its texture goes after the first frame of oso's that
/// does not show it.
#[derive(Clone)]
pub enum Picture {
    Still(PaneImage),
    Live(LiveImage),
}

/// Where a device's screen and its frame go in a pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceFrame {
    /// The screen's left, top, width and height, in pixels from the pane's top left.
    pub screen: [u32; 4],
}

impl DeviceFrame {
    /// The largest frame in a pane of `room` pixels for a screen shaped as `shape`, its width and
    /// height, centred; `None` with no room for one.
    pub fn fitted(room: (u32, u32), shape: (u32, u32)) -> Option<Self> {
        if shape.0 == 0 || shape.1 == 0 {
            return None;
        }
        let (width, height) = (f64::from(shape.0), f64::from(shape.1));
        let around = 2.0 * f64::from(BAND + LINE + RING) * width.min(height);
        let scale =
            (f64::from(room.0) / (width + around)).min(f64::from(room.1) / (height + around));
        // The band, the line and the ring are rounded, each by a pixel at most on both sides.
        let whole = |side: f64| {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a side within the room, which is a u32"
            )]
            let whole = (side * scale).floor() as u32;
            whole.saturating_sub(6)
        };
        let (width, height) = (whole(width), whole(height));
        (width > 0 && height > 0).then(|| Self {
            screen: [(room.0 - width) / 2, (room.1 - height) / 2, width, height],
        })
    }

    /// Where a point of the screen is, given as parts of [`u16::MAX`] from its left and its top, in
    /// pixels from the pane's top left.
    #[must_use]
    pub fn place(self, (x, y): (u16, u16)) -> [u32; 2] {
        let [left, top, width, height] = self.screen;
        let along = |from: u32, side: u32, part: u16| {
            let along = u64::from(side) * u64::from(part) / u64::from(u16::MAX);
            from + u32::try_from(along).unwrap_or(side)
        };
        [along(left, width, x), along(top, height, y)]
    }

    /// The width of the ring, in pixels.
    pub(crate) fn ring(self) -> f32 {
        (self.short() * RING).round().max(1.0)
    }

    /// The width of the black band and of the line around it, in pixels.
    pub(crate) fn widths(self) -> (f32, f32) {
        let short = self.short();
        (
            (short * BAND).round().max(1.0),
            (short * LINE).round().max(1.0),
        )
    }

    /// The radius of the screen's own corners, and whether a picture's are cut to it.
    ///
    /// They are near the real ones by its proportions: a phone's with a screen to its edges, an older
    /// phone's, and a tablet's. A picture's square corners are cut if they would reach past the
    /// frame's round ones, as those of a phone with a screen to its edges do. `near_square` is
    /// [`DeviceView::near_square`]: a phone's are cut to a small radius then, and any other screen has
    /// a tablet's.
    pub(crate) fn corners(self, near_square: bool) -> (f32, bool) {
        let [_, _, width, height] = self.screen;
        let long = f64::from(width.max(height)) / f64::from(width.min(height).max(1));
        let part = match long {
            // Whole pixels can make a tablet's 1.6 a little more.
            long if near_square && long > 1.7 => return (self.short() * NEAR_SQUARE, true),
            _ if near_square => 0.03,
            long if long > 1.9 => 0.154,
            long if long > 1.6 => 0.06,
            _ => 0.03,
        };
        let radius = self.short() * part;
        let (band, _) = self.widths();
        // From the middle of the frame's corner to the screen's square one, along the diagonal.
        (radius, radius * std::f32::consts::SQRT_2 > radius + band)
    }

    fn short(self) -> f32 {
        let [_, _, width, height] = self.screen;
        #[expect(
            clippy::cast_precision_loss,
            reason = "a screen's side within a pane fits an f32's mantissa"
        )]
        let short = width.min(height) as f32;
        short
    }
}

#[cfg(test)]
mod tests {
    use super::DeviceFrame;

    /// The frame's outer size: the screen, its band, its line and the ring.
    fn outer(frame: DeviceFrame) -> (f32, f32) {
        let (band, line) = frame.widths();
        let [_, _, width, height] = frame.screen;
        let around = 2.0 * (band + line + frame.ring());
        (width as f32 + around, height as f32 + around)
    }

    #[test]
    fn a_frame_fits_its_pane_whole_and_centred_in_the_devices_shape() {
        for (room, shape) in [
            ((900, 1400), (1206, 2622)),
            ((300, 1400), (1206, 2622)),
            ((900, 1400), (1640, 2360)),
            ((900, 1400), (750, 1334)),
            ((1400, 300), (2622, 1206)),
        ] {
            let frame = DeviceFrame::fitted(room, shape).unwrap();
            let (width, height) = outer(frame);
            assert!(
                width <= room.0 as f32 && height <= room.1 as f32,
                "{room:?} {shape:?}"
            );
            let fills = (room.0 as f32 - width < 14.0) || (room.1 as f32 - height < 14.0);
            assert!(fills, "{room:?} {shape:?}: {width} x {height}");
            let [left, top, width, height] = frame.screen;
            assert_eq!((left, top), ((room.0 - width) / 2, (room.1 - height) / 2));
            let wanted = f64::from(shape.0) / f64::from(shape.1);
            let got = f64::from(width) / f64::from(height);
            assert!((wanted / got - 1.0).abs() < 0.02, "{wanted} {got}");
        }
        assert_eq!(DeviceFrame::fitted((3, 3), (402, 874)), None);
        assert_eq!(DeviceFrame::fitted((300, 300), (0, 874)), None);
    }

    #[test]
    fn the_corners_follow_the_proportions() {
        let radius = |shape| {
            let frame = DeviceFrame::fitted((2000, 2000), shape).unwrap();
            frame.corners(false).0 / frame.short()
        };
        assert!(radius((402, 874)) > radius((375, 667)));
        assert!(radius((375, 667)) > radius((820, 1180)));
        assert!(
            (radius((402, 874)) - radius((874, 402))).abs() < 1e-6,
            "either way up"
        );
        let reaches = |shape| {
            let frame = DeviceFrame::fitted((2000, 2000), shape).unwrap();
            frame.corners(false).1
        };
        assert!(reaches((402, 874)) && reaches((874, 402)));
        // An older phone's picture and a tablet's stay whole: they have no mask, or keep within.
        assert!(!reaches((375, 667)) && !reaches((820, 1180)));
    }

    #[test]
    fn near_square_corners_are_a_phones_alone_and_cut_little_in_a_pane_of_any_size() {
        for side in [100, 122, 400, 1001, 2000] {
            let corners = |shape| {
                let frame = DeviceFrame::fitted((side, side), shape).unwrap();
                let (radius, cut) = frame.corners(true);
                ((radius / frame.short() * 1000.0).round(), cut)
            };
            for phone in [(1080, 2400), (2400, 1080), (1080, 1920)] {
                assert_eq!(corners(phone), (40.0, true), "{phone:?} in {side}");
            }
            for tablet in [(1280, 800), (800, 1280), (1600, 2560), (2208, 1840)] {
                assert_eq!(corners(tablet), (30.0, false), "{tablet:?} in {side}");
            }
        }
    }
}
