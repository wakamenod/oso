//! Tests of a change's bar: where its parts go, and the room it leaves the panels.
//!
//! Must not depend on: `capture`, `paint` or a font backend; a fake atlas stands for glyphs.

use oso_core::buffer::Buffer;
use oso_core::frame::CellRect;

use super::MAX_PARTS;
use crate::pane::{Face, PaneContent, Sprites, TextView};
use crate::scene::Scene;
use crate::scene::tests::{FakeAtlas, LIMITS, build, pane, rect, text_view, theme};

/// The scene of three rows of 30 cells of 10 × 20 px, past an 8 px margin, with `changes`, in a
/// pane dimmed by `dim`.
fn scene_of(changes: &[(CellRect, [u16; 2])], dim: f32) -> Scene {
    let buffer = Buffer::from_text("t", "a\nb\nc\n");
    let view = TextView {
        sprites: Sprites {
            changes,
            ..Sprites::default()
        },
        ..text_view(&buffer)
    };
    let mut pane = pane(0, rect(0, 0, 3, 30), 0, PaneContent::Text(view));
    pane.dim = dim;
    let mut scene = Scene::new(LIMITS, theme());
    build(&mut scene, &[pane], &mut FakeAtlas::default());
    scene
}

#[test]
fn the_part_added_is_filled_and_the_part_removed_after_a_gap_is_an_outline() {
    // 16 eighths of a cell are 20 px, and 8 are 10; the gap is 1.
    let scene = scene_of(&[(rect(1, 10, 1, 12), [16, 8])], 0.0);
    let [added, removed] = scene.rounded() else {
        panic!("two parts");
    };
    let (green, red) = (
        theme().foreground(Face::DiffAdded),
        theme().foreground(Face::DiffRemoved),
    );
    let [x, y, width, height] = added.rect;
    assert_eq!([x, width], [108.0, 20.0]);
    assert_eq!((added.fill, added.params[0]), (green, 0.0));
    assert_eq!(added.radii, [height / 2.0; 4], "its ends are round");
    // In the middle of the second row, to a pixel.
    assert!((y + height / 2.0 - 38.0).abs() <= 1.0, "{y} {height}");
    assert!(height < 10.0, "slim: {height}");
    // The line is drawn outside its box, so the box is one line in.
    let line = removed.params[0];
    assert!(line > 0.0);
    assert_eq!((removed.fill[3], removed.outline), (0.0, red));
    let [left, _, inner, _] = removed.rect;
    assert_eq!([left - line, inner + 2.0 * line], [129.0, 10.0]);
}

#[test]
fn a_change_of_one_kind_starts_its_bar_and_one_of_none_has_no_bar() {
    let scene = scene_of(
        &[
            (rect(0, 10, 1, 12), [0, 8]),
            (rect(1, 10, 1, 12), [8, 0]),
            (rect(2, 10, 1, 12), [0, 0]),
        ],
        0.0,
    );
    let [removed, added] = scene.rounded() else {
        panic!("one part for each change of one kind");
    };
    assert_eq!(removed.rect[0] - removed.params[0], 108.0);
    assert_eq!(added.rect[0], 108.0);
}

#[test]
fn a_bar_is_dimmed_with_the_window_it_is_in() {
    let change = [(rect(0, 10, 1, 12), [8, 0])];
    let [bright, dim] = [0.0, 0.3].map(|dim| scene_of(&change, dim).rounded()[0].fill);
    assert_ne!(bright, dim);
}

#[test]
fn bars_leave_the_panels_their_boxes() {
    let many = vec![(rect(0, 10, 1, 12), [8, 8]); 1000];
    let parts = scene_of(&many, 0.0).rounded().len();
    assert_eq!(parts, MAX_PARTS);
}

/// What the most bars of a frame add to building it, beside the same rows without them.
#[test]
#[ignore = "measures; run in release with --nocapture"]
#[expect(clippy::disallowed_macros, reason = "the measure prints its timings")]
fn a_frame_with_the_most_bars() {
    let text = "a\n".repeat(MAX_PARTS / 2);
    let buffer = Buffer::from_text("t", &text);
    let rows = MAX_PARTS / 2;
    let many: Vec<_> = (0..rows)
        .map(|row| (rect(row, 10, 1, 12), [48, 47]))
        .collect();
    for (what, changes) in [("without", &[][..]), ("with", &many[..])] {
        let mut scene = Scene::new(LIMITS, theme());
        let mut atlas = FakeAtlas::default();
        let mut frame = || {
            let view = TextView {
                sprites: Sprites {
                    changes,
                    ..Sprites::default()
                },
                ..text_view(&buffer)
            };
            let pane = pane(0, rect(0, 0, rows, 30), 0, PaneContent::Text(view));
            let start = std::time::Instant::now();
            build(&mut scene, &[pane], &mut atlas);
            start.elapsed()
        };
        let mut took: Vec<_> = (0..501).map(|_| frame()).collect();
        took.sort();
        println!("{what}: median {:?}, p99 {:?}", took[250], took[495]);
        let bytes = std::mem::size_of_val(scene.rounded());
        println!("{what}: {} boxes, {bytes} bytes", scene.rounded().len());
    }
}
