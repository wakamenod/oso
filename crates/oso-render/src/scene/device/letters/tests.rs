//! Tests of the hint letters' boxes: where they are, their colours, and that they are over the picture.
//!
//! Must not depend on: a GPU or a font backend.

use super::*;
use crate::pane::{DeviceFrame, DeviceView, PaneContent, PaneImage, Picture};
use crate::scene::Scene;
use crate::scene::tests::{FakeAtlas, LIMITS, build, pane, rect};
use crate::theme::theme_at;

/// A pane of 20 rows of 20 px by 40 cells of 10, with `letters` on a device's picture, whose screen it
/// gives too.
fn drawn(letters: &[([u32; 2], String)], dim: f32) -> (Scene, [u32; 4]) {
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
        letters,
        agent: None,
    };
    let mut device = pane(0, rect(0, 0, 20, 40), 0, PaneContent::Device(view));
    device.dim = dim;
    let mut scene = Scene::new(LIMITS, theme_at(0));
    build(&mut scene, &[device], &mut FakeAtlas::default());
    (scene, frame.screen)
}

/// The boxes, each its edge and its inside.
fn boxes(scene: &Scene) -> Vec<(Rect, Rect)> {
    let ours: Vec<Rect> = (scene.rects().iter())
        .filter(|rect| [colour(EDGE), colour(BOX)].contains(&rect.color))
        .copied()
        .collect();
    ours.chunks_exact(2).map(|two| (two[0], two[1])).collect()
}

#[test]
fn each_box_is_at_its_corner_over_the_picture_with_its_letters_inside() {
    for dim in [0.0, 0.3] {
        let (_, [left, top, ..]) = drawn(&[], dim);
        let at = [left + 30, top + 40];
        let (scene, _) = drawn(&[(at, "SA".into())], dim);
        let [(edge, inside)] = boxes(&scene)[..] else {
            panic!("one box");
        };
        assert_eq!((edge.color, inside.color), (colour(EDGE), colour(BOX)));
        // The picture is on the screen, whose place the pane's own margin moves.
        let picture = scene.images()[0].instance.rect;
        assert_eq!(
            [edge.position[0] - picture[0], edge.position[1] - picture[1]],
            [30.0, 40.0]
        );
        let inks: Vec<_> = scene.quads().iter().collect();
        assert_eq!(inks.len(), 2);
        for quad in inks {
            assert_eq!(quad.color, colour(INK));
            let ([x, y], [width, height]) = (quad.position(), quad.size());
            let ([left, top], [wide, high]) = (inside.position, inside.size);
            assert!(x >= left && y >= top && x + width <= left + wide && y + height <= top + high);
        }
        // In front of the layer the picture is in.
        let layers = scene.layers();
        let of = |found: &dyn Fn(&crate::scene::LayerDraw) -> bool| layers.iter().position(found);
        let with_picture = of(&|layer| !layer.images.is_empty()).unwrap();
        let with_letters = of(&|layer| !layer.quads.is_empty()).unwrap();
        assert!(with_letters > with_picture);
    }
}

#[test]
fn a_box_at_the_edge_is_moved_back_onto_the_screen() {
    let (_, [left, top, width, height]) = drawn(&[], 0.0);
    let corner = [left + width - 1, top + height - 1];
    let (scene, _) = drawn(&[(corner, "S".into())], 0.0);
    let [(edge, _)] = boxes(&scene)[..] else {
        panic!("one box");
    };
    let [x, y, wide, high] = scene.images()[0].instance.rect;
    assert_eq!(edge.position[0] + edge.size[0], x + wide);
    assert_eq!(edge.position[1] + edge.size[1], y + high);
}

#[test]
fn as_many_boxes_as_there_is_room_for_are_whole() {
    let many: Vec<_> = (0..500).map(|n| ([n % 300, n], "SAD".to_owned())).collect();
    let (scene, _) = drawn(&many, 0.0);
    assert!(scene.rects().len() <= LIMITS.rects && scene.quads().len() <= LIMITS.quads);
    for (edge, inside) in boxes(&scene) {
        assert_eq!((edge.color, inside.color), (colour(EDGE), colour(BOX)));
    }
}
