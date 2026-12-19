//! Tests of a message's bar (ADR 0327): where it is, its width, and the glyphs it stands for.
//!
//! Must not depend on: `capture`, `paint` or a font backend; a fake text system shapes.

use oso_core::buffer::Buffer;
use oso_core::frame::CellRect;

use super::{is_bar, on};
use crate::pane::{Face, PaneContent};
use crate::scene::Scene;
use crate::scene::tests::{FakeAtlas, LIMITS, build, pane, rect, text_view, theme};

/// `text` in a pane at row 1, column 2, with `fills` behind it.
fn scene_of(text: &str, fills: &[(Face, &[CellRect])]) -> Scene {
    let buffer = Buffer::from_text("t", text);
    let mut view = text_view(&buffer);
    view.fills = fills;
    let mut scene = Scene::new(LIMITS, theme());
    let content = PaneContent::Text(view);
    build(
        &mut scene,
        &[pane(0, rect(1, 2, 4, 20), 0, content)],
        &mut FakeAtlas::default(),
    );
    scene
}

/// The frame's row and column of each glyph drawn.
fn glyphs(scene: &Scene) -> Vec<(i32, i32)> {
    (scene.quads().iter())
        .map(|quad| {
            let [x, y] = quad.position();
            ((y as i32 - 12) / 20, (x as i32 - 9) / 10)
        })
        .collect()
}

#[test]
fn a_bar_is_three_points_wide_in_its_marks_colour_down_all_its_rows() {
    for face in [Face::SessionPromptMark, Face::SessionBriefMark] {
        let rows = [rect(1, 2, 2, 2)];
        let scene = scene_of("> a\n  b\n", &[(face, &rows)]);
        let [bar] = scene.rects() else {
            panic!("{:?}", scene.rects());
        };
        assert_eq!(bar.position, [28.0, 28.0]);
        assert_eq!(bar.size[1], 40.0, "both rows, with nothing between");
        assert!((1.0..10.0).contains(&bar.size[0]), "{bar:?}");
        assert_eq!(bar.size[0], bar.size[0].round());
        assert_eq!(bar.color, theme().foreground(face));
    }
}

#[test]
fn the_mark_a_bar_stands_for_is_not_drawn_and_the_words_are() {
    let rows = [rect(1, 2, 1, 2)];
    let with = scene_of("> ab\n> c\n", &[(Face::SessionPromptMark, &rows)]);
    assert_eq!(glyphs(&with), [(1, 4), (1, 5), (2, 2), (2, 3), (2, 4)]);
    // Any other fill hides nothing.
    let without = scene_of("> ab\n> c\n", &[(Face::CurrentLine, &rows)]);
    assert_eq!(glyphs(&without)[0], (1, 2));
}

#[test]
fn only_the_rows_of_a_bar_are_its_own() {
    let bars = [rect(3, 2, 2, 2), rect(9, 2, 1, 2)];
    let fills: [(Face, &[CellRect]); 2] = [
        (Face::DiffAdded, &[rect(0, 0, 40, 40)]),
        (Face::SessionBriefMark, &bars),
    ];
    assert!(is_bar(Face::SessionBriefMark) && !is_bar(Face::DiffAdded));
    for (row, columns) in [(2, 0..0), (3, 2..4), (4, 2..4), (5, 0..0), (9, 2..4)] {
        assert_eq!(on(&fills, row), columns, "{row}");
    }
}
