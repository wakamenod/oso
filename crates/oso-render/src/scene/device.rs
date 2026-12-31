//! A device's frame, its screen and the words on it (ADR 0357): two rounded boxes, the frame's and
//! an empty screen's, with the picture over them and the words' glyphs in fixed light colours, as
//! what is under them is black in every theme. While what is typed goes to the device, an orange
//! ring is around the frame. A finger's circle goes over the picture, and hint letters over that. A
//! frame around what an agent acted on goes over the picture too.
//!
//! Must not depend on: `text_pane` or `grid_pane`, `paint` or a font backend.

use oso_core::frame::{CellRect, PixelRect};
use oso_platform::text::TextSystem;

use super::image_pane::{draw_image, draw_live};
use super::lines::draw_lines;
use super::{Draws, GlyphSource, panel};
use crate::pane::{DeviceView, Face, ImageView, Picture, Placement, Shown};
use crate::rows::Rows;
use crate::shape::MAX_ROUNDED;
use crate::text::Layout;
use crate::theme::decode;

mod agent;
mod finger;
mod letters;

/// The colours, in sRGB: the ring, as a header's pill is then, the frame, the line around it, an
/// empty screen, its words and its keys.
const RING: [u8; 3] = [0xff, 0x9d, 0x4d];
const BLACK: [u8; 3] = [0, 0, 0];
const LINE: [u8; 3] = [0x5c, 0x60, 0x6b];
const EMPTY: [u8; 3] = [0x0b, 0x0c, 0x10];
const WORDS: [u8; 3] = [0xb2, 0xb0, 0xaa];
const KEYS: [u8; 3] = [0x71, 0xa4, 0xff];

fn colour(srgb: [u8; 3]) -> [f32; 4] {
    let [r, g, b] = srgb.map(|value| decode(f32::from(value) / 255.0));
    [r, g, b, 1.0]
}

/// Draws `view` in `region`.
pub(super) fn draw_device<G: GlyphSource>(
    draws: &mut Draws,
    view: &DeviceView<'_>,
    (layout, region): (&Layout, CellRect),
    (rows, system, glyphs): (&mut Rows, &mut dyn TextSystem, &mut G),
) {
    let Some(pane) = layout.frame_cells(region) else {
        return;
    };
    let frame = view.frame;
    #[expect(
        clippy::cast_precision_loss,
        reason = "a screen within a pane fits an f32's mantissa"
    )]
    let [left, top, width, height] = frame.screen.map(|side| side as f32);
    let screen = PixelRect {
        x: pane.x + left,
        y: pane.y + top,
        width,
        height,
    };
    draw_boxes(draws, view, (screen, pane));
    if let Some(picture) = view.image {
        draw_picture(draws, picture, view, (layout, region));
        if let Some(at) = view.finger {
            finger::draw_finger(draws, at, frame, (layout, region));
        }
        letters::draw_letters(
            draws,
            view.letters,
            (screen, pane),
            layout,
            (&mut *system, &mut *glyphs),
        );
        if let Some(place) = view.agent {
            agent::draw_agent(
                draws,
                place,
                (screen, pane),
                layout,
                (&mut *system, &mut *glyphs),
            );
        }
    }
    // Undimmed, so that a key's glyphs are told by the colour they are drawn in: the frame's words
    // stay as they are in a window not in use.
    let dim = std::mem::take(&mut draws.dim.amount);
    let from = draws.quads.len();
    draw_lines(
        draws,
        (view.words, &[]),
        (layout, None),
        region.rows,
        rows,
        (system, false),
        glyphs,
    );
    let key = draws.theme.foreground(Face::Key);
    for quad in &mut draws.quads[from..] {
        let ink = if quad.color == key { KEYS } else { WORDS };
        *quad = quad.inked(colour(ink), colour(EMPTY));
    }
    draws.dim.amount = dim;
}

/// Draws the frame around `screen` in the `pane`, an empty screen, and the ring while there is one.
fn draw_boxes(draws: &mut Draws, view: &DeviceView<'_>, (screen, pane): (PixelRect, PixelRect)) {
    let frame = view.frame;
    let (band, line) = frame.widths();
    let body = PixelRect {
        x: screen.x - band,
        y: screen.y - band,
        width: screen.width + 2.0 * band,
        height: screen.height + 2.0 * band,
    };
    let (radius, _) = frame.corners(view.near_square);
    let around = panel::framed(
        body,
        (radius + band, colour(BLACK)),
        (colour(LINE), line),
        pane,
    );
    let empty = (view.image.is_none())
        .then(|| panel::framed(screen, (radius, colour(EMPTY)), ([0.0; 4], 0.0), pane))
        .flatten();
    let ring = (view.ring)
        .then(|| {
            let outside = PixelRect {
                x: body.x - line,
                y: body.y - line,
                width: body.width + 2.0 * line,
                height: body.height + 2.0 * line,
            };
            let radius = radius + band + line;
            panel::framed(
                outside,
                (radius, [0.0; 4]),
                (colour(RING), frame.ring()),
                pane,
            )
        })
        .flatten();
    let room = MAX_ROUNDED.saturating_sub(draws.rounded.len());
    (draws.rounded).extend(around.into_iter().chain(empty).chain(ring).take(room));
}

/// Draws `picture` on `frame`'s screen.
fn draw_picture(
    draws: &mut Draws,
    picture: &Picture,
    view: &DeviceView<'_>,
    (layout, region): (&Layout, CellRect),
) {
    let [left, top, width, height] = view.frame.screen;
    let shown = Shown {
        width,
        height,
        scroll: (0, 0),
        turns: 0,
        flipped: false,
        inset: (left, top),
    };
    let before = draws.images.len();
    match picture {
        Picture::Still(image) => {
            let image = ImageView {
                image,
                dim: false,
                placement: Placement::Shown(shown),
                marks: &[],
                recolour: None,
            };
            draw_image(draws, &image, layout, region);
        }
        Picture::Live(image) => draw_live(draws, image, shown, (layout, region)),
    }
    // A picture's corners are square: those that reach past the frame are cut. A still's are
    // black by `simctl`'s mask, and a live frame's show what is on the screen.
    let (radius, cut) = view.frame.corners(view.near_square);
    if cut {
        for drawn in &mut draws.images[before..] {
            drawn.instance.radius = radius;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{EMPTY, KEYS, LINE, RING, WORDS, colour};
    use crate::pane::{DeviceFrame, DeviceView, Face, PaneContent, PaneImage, Picture, Span};
    use crate::scene::Scene;
    use crate::scene::tests::{FakeAtlas, LIMITS, build, pane, rect};
    use crate::theme::{sources, theme_at};

    /// A pane of 20 rows of 20 px by 40 cells of 10 and what it draws in the theme at `theme`.
    fn drawn(theme: usize, image: Option<&Picture>, dim: f32) -> Scene {
        touched(theme, image, None, dim)
    }

    fn touched(theme: usize, image: Option<&Picture>, finger: Option<[u32; 2]>, dim: f32) -> Scene {
        let words: [&[Span<'_>]; 2] = [
            &[Span {
                text: "off",
                face: Face::Text,
            }],
            &[Span {
                text: "g",
                face: Face::Key,
            }],
        ];
        let view = DeviceView {
            frame: DeviceFrame::fitted((400, 400), (402, 874)).unwrap(),
            near_square: false,
            image,
            finger,
            ring: false,
            words: if image.is_some() { &[] } else { &words },
            letters: &[],
            agent: None,
        };
        let mut device = pane(0, rect(0, 0, 20, 40), 0, PaneContent::Device(view));
        device.dim = dim;
        let mut scene = Scene::new(LIMITS, theme_at(theme));
        build(&mut scene, &[device], &mut FakeAtlas::default());
        scene
    }

    #[test]
    fn an_empty_screen_is_dark_with_light_words_in_every_theme_and_in_a_window_not_in_use() {
        for theme in 0..sources().len() {
            for dim in [0.0, 0.3] {
                let scene = drawn(theme, None, dim);
                let [frame, screen] = scene.rounded() else {
                    panic!("the frame and its screen");
                };
                assert_eq!(frame.fill, [0.0, 0.0, 0.0, 1.0]);
                assert_eq!(frame.outline, colour(LINE));
                assert_eq!(screen.fill, colour(EMPTY));
                assert!(frame.radii[0] > screen.radii[0]);
                let inks: Vec<[f32; 4]> = scene.quads().iter().map(|quad| quad.color).collect();
                let (words, key) = (colour(WORDS), colour(KEYS));
                assert_eq!(inks, [words, words, words, key], "{theme} {dim}");
            }
        }
    }

    fn still() -> Picture {
        Picture::Still(PaneImage {
            id: 1,
            version: 1,
            keep: false,
            width: 2,
            height: 4,
            pixels: vec![255; 32].into(),
        })
    }

    #[test]
    fn a_finger_is_a_picture_over_the_devices_around_its_point_and_none_without_a_picture() {
        let still = still();
        let scene = touched(0, Some(&still), Some([200, 100]), 0.0);
        let [picture, finger] = scene.images() else {
            panic!("the device's and the finger's");
        };
        let [x, y, width, height] = finger.instance.rect;
        assert_eq!(width, height);
        let [left, top, ..] = DeviceFrame::fitted((400, 400), (402, 874)).unwrap().screen;
        let [screen_x, screen_y, ..] = picture.instance.rect;
        let pane = [screen_x - left as f32, screen_y - top as f32];
        let middle = [x + width / 2.0 - pane[0], y + height / 2.0 - pane[1]];
        assert_eq!(middle, [200.0, 100.0]);
        assert_eq!(finger.instance.radius, 0.0, "it is round by itself");
        // At the pane's corner a quarter of it is left.
        let corner = touched(0, Some(&still), Some([0, 0]), 0.0);
        let [_, _, quarter, _] = corner.images()[1].instance.rect;
        assert_eq!(quarter, width / 2.0);
        assert!(touched(0, None, Some([200, 100]), 0.0).images().is_empty());
    }

    #[test]
    fn a_picture_fills_the_screen_inside_the_frame() {
        let still = still();
        let scene = drawn(0, Some(&still), 0.0);
        assert_eq!(scene.rounded().len(), 1, "no empty screen under it");
        let [picture] = scene.images() else {
            panic!("one picture");
        };
        let [x, y, width, height] = picture.instance.rect;
        let radius = picture.instance.radius;
        assert!(radius > 0.0 && radius < scene.rounded()[0].radii[0]);
        let [left, top, wide, high] = scene.rounded()[0].rect;
        let band = x - left;
        assert!(band >= 1.0);
        assert_eq!(
            [y - top, wide - width, high - height],
            [band, 2.0 * band, 2.0 * band]
        );
    }

    /// Its picture, its frame's outside and an empty screen all have the small corners.
    #[test]
    fn near_square_corners_are_those_of_the_picture_the_frame_and_an_empty_screen() {
        let still = still();
        let frame = DeviceFrame::fitted((400, 400), (1080, 2400)).unwrap();
        let of = |image| {
            let view = DeviceView {
                frame,
                near_square: true,
                image,
                finger: None,
                ring: false,
                words: &[],
                letters: &[],
                agent: None,
            };
            let device = pane(0, rect(0, 0, 20, 40), 0, PaneContent::Device(view));
            let mut scene = Scene::new(LIMITS, theme_at(0));
            build(&mut scene, &[device], &mut FakeAtlas::default());
            scene
        };
        let (radius, _) = frame.corners(true);
        let (band, _) = frame.widths();
        let shown = of(Some(&still));
        assert_eq!(shown.images()[0].instance.radius, radius);
        let empty = of(None);
        assert_eq!(empty.rounded()[1].radii, [radius; 4]);
        for scene in [shown, empty] {
            assert!(scene.rounded()[0].radii[0] >= radius + band);
        }
    }

    /// The ring is around the frame, inside the room there always is for it, and moves nothing.
    #[test]
    fn a_ring_is_just_outside_the_line_and_only_while_it_is_asked_for() {
        let still = still();
        let frame = DeviceFrame::fitted((400, 400), (402, 874)).unwrap();
        let of = |ring| {
            let view = DeviceView {
                frame,
                near_square: false,
                image: Some(&still),
                finger: None,
                ring,
                words: &[],
                letters: &[],
                agent: None,
            };
            let device = pane(0, rect(0, 0, 20, 40), 0, PaneContent::Device(view));
            let mut scene = Scene::new(LIMITS, theme_at(0));
            build(&mut scene, &[device], &mut FakeAtlas::default());
            scene
        };
        let (without, with) = (of(false), of(true));
        assert_eq!(without.images()[0].instance, with.images()[0].instance);
        let rings = |scene: &Scene| {
            (scene.rounded().iter())
                .filter(|one| one.outline == colour(RING))
                .map(|one| one.rect)
                .collect::<Vec<_>>()
        };
        assert!(rings(&without).is_empty());
        let [[x, y, width, height]] = rings(&with)[..] else {
            panic!("one ring");
        };
        assert_eq!(with.rounded().len(), without.rounded().len() + 1);
        let [left, top, wide, high] = without.rounded()[0].rect;
        assert!(x < left && y < top && x + width > left + wide && y + height > top + high);
        assert!(x >= 0.0 && y >= 0.0 && height <= 400.0, "{x} {y} {height}");
    }
}
