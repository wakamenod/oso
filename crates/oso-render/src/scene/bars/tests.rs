//! Tests of a message's bar (ADR 0327): where it is, its width, and the glyphs it stands for.
//!
//! Must not depend on: `capture`, `paint` or a font backend; a fake text system shapes.

use oso_core::buffer::Buffer;
use oso_core::display_map::DisplayPoint;
use oso_core::frame::CellRect;
use oso_core::syntax::{Highlight, Highlights};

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

/// A request's (ADR 0353): in the padding, up to its cells, hiding no glyph; and none without one.
#[test]
fn a_requests_bar_is_in_the_padding_beside_its_cells() {
    use oso_core::frame::Cards;

    use crate::scene::Origins;

    let buffer = Buffer::from_text("t", "$ ls\n");
    let rows = [rect(1, 2, 1, 20)];
    let fills: [(Face, &[CellRect]); 1] = [(Face::RequestTitle, &rows)];
    let of = |sides: Option<u32>| {
        let mut view = text_view(&buffer);
        view.fills = &fills;
        let mut scene = Scene::new(LIMITS, theme());
        let cards = sides.map(|sides| Cards {
            gap: 12,
            padding: 8,
            sides,
        });
        // The window's cells start at (40, 30).
        let origins = [(rect(1, 2, 4, 20), [20, 10])];
        scene.place(cards, Origins { cells: &origins });
        let content = PaneContent::Text(view);
        build(
            &mut scene,
            &[pane(0, rect(1, 2, 4, 20), 0, content)],
            &mut FakeAtlas::default(),
        );
        scene
    };
    let wide = |scene: &Scene| {
        let [bar] = scene.rects() else {
            panic!("{:?}", scene.rects());
        };
        assert_eq!(bar.position[0] + bar.size[0], 40.0, "up to its cells");
        assert_eq!((bar.position[1], bar.size[1]), (30.0, 20.0));
        assert_eq!(bar.color, theme().foreground(Face::RequestTitle));
        bar.size[0]
    };
    let padded = of(Some(16));
    // As wide as a message's.
    let message = scene_of("> a\n", &[(Face::SessionPromptMark, &[rect(1, 2, 1, 2)])]);
    assert_eq!(wide(&padded), message.rects()[0].size[0]);
    assert_eq!(wide(&of(Some(1))), 1.0, "no wider than the padding");
    // With no padding there is none, and each glyph is drawn in any of them.
    for none in [of(Some(0)), of(None)] {
        assert!(none.rects().is_empty(), "{:?}", none.rects());
        assert_eq!(none.quads().len(), 4);
    }
    assert_eq!(padded.quads().len(), 4, "the mark too");
}

/// The bar is beside the cells, so their text is on the ground alone and keeps its colours.
#[test]
fn text_beside_a_requests_bar_keeps_its_faces() {
    let buffer = Buffer::from_text("t", "ab");
    let mut highlights = Highlights::new(2);
    let runs = [Highlight::RequestTitle, Highlight::RequestKey].map(|own| (1, Some(own)));
    highlights.replace(0..2, runs);
    let row = [rect(0, 0, 1, 20)];
    let fills: [(Face, &[CellRect]); 2] = [(Face::Request, &row), (Face::RequestTitle, &row)];
    let mut view = text_view(&buffer);
    view.fills = &fills;
    view.highlights = Some(&highlights);
    view.cursor = DisplayPoint::new(1000, 0);
    let mut scene = Scene::new(LIMITS, theme());
    let content = PaneContent::Text(view);
    let panes = [pane(0, rect(0, 0, 1, 20), 0, content)];
    build(&mut scene, &panes, &mut FakeAtlas::default());
    let drawn: Vec<_> = scene.quads().iter().map(|quad| quad.color()).collect();
    let inks = [Face::RequestTitle, Face::Key].map(|face| theme().foreground(face));
    assert_eq!(drawn, inks);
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
