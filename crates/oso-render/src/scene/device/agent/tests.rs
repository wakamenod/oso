//! Tests of the frame around what an agent acted on: where its bars and its word are, and that none
//! leaves the screen.
//!
//! Must not depend on: a GPU or a font backend.

use super::*;
use crate::pane::{DeviceFrame, DeviceView, PaneContent, PaneImage, Picture};
use crate::scene::Scene;
use crate::scene::tests::{FakeAtlas, LIMITS, build, pane, rect};
use crate::theme::theme_at;

/// The orange boxes for this place on a device's picture, and the screen.
fn drawn(agent: Option<[u32; 4]>) -> (Vec<Rect>, usize, [f32; 4]) {
    let picture = Picture::Still(PaneImage {
        id: 1,
        version: 1,
        keep: false,
        width: 2,
        height: 4,
        pixels: vec![255; 32].into(),
    });
    let frame = DeviceFrame::fitted((400, 400), (402, 874)).unwrap();
    let view = DeviceView {
        frame,
        near_square: false,
        image: Some(&picture),
        finger: None,
        ring: false,
        words: &[],
        letters: &[],
        agent,
    };
    let device = pane(0, rect(0, 0, 20, 40), 0, PaneContent::Device(view));
    let mut scene = Scene::new(LIMITS, theme_at(0));
    build(&mut scene, &[device], &mut FakeAtlas::default());
    let ours = (scene.rects().iter())
        .filter(|rect| rect.color == colour(RING))
        .copied()
        .collect();
    let glyphs = scene.layers().iter().map(|layer| layer.quads.len()).sum();
    // The picture is on the screen, whose place the pane's own margin moves.
    (ours, glyphs, scene.images()[0].instance.rect)
}

#[test]
fn the_frame_is_around_the_place_with_its_word_above() {
    let (none, without, screen) = drawn(None);
    assert!(none.is_empty());
    let [left, top, ..] = DeviceFrame::fitted((400, 400), (402, 874)).unwrap().screen;
    let (rects, with, _) = drawn(Some([left + 40, top + 100, 60, 30]));
    assert_eq!(rects.len(), 4 + 2, "four bars, and a box and its edge");
    assert_eq!(with - without, WORD.len());
    let [above, below, before, after] = [rects[0], rects[1], rects[2], rects[3]];
    let (x, y) = (screen[0] + 40.0, screen[1] + 100.0);
    assert!(above.position[1] + above.size[1] <= y && below.position[1] >= y + 30.0);
    assert!(before.position[0] + before.size[0] <= x && after.position[0] >= x + 60.0);
    let word = rects[4];
    assert!(word.position[1] + word.size[1] <= above.position[1] + 1.0);
}

#[test]
fn nothing_of_it_leaves_the_screen() {
    let whole = DeviceFrame::fitted((400, 400), (402, 874)).unwrap().screen;
    let [left, top, width, height] = whole;
    for place in [
        whole,
        [left, top, 5, 5],
        [left + width - 5, top + height - 5, 5, 5],
    ] {
        let (rects, _, screen) = drawn(Some(place));
        assert_eq!(rects.len(), 6);
        for rect in rects {
            for (at, size, from, length) in [
                (rect.position[0], rect.size[0], screen[0], screen[2]),
                (rect.position[1], rect.size[1], screen[1], screen[3]),
            ] {
                assert!(
                    at >= from - 0.5 && at + size <= from + length + 0.5,
                    "{place:?}"
                );
            }
        }
    }
}
