//! Tests of a card's edge (ADR 0298): one rounded outline just outside its pane's cells, in its
//! face's foreground, with no fill and no shadow; and a header's pill (ADR 0300), a filled box
//! the row high.
//!
//! Must not depend on: `capture`, `paint` or a font backend; a fake text system shapes.

use crate::pane::{Face, Layer, Pane, PaneContent};
use crate::scene::Scene;
use crate::scene::tests::{FakeAtlas, LIMITS, build, pane, rect, theme};

fn edge(region: oso_core::frame::CellRect, face: Face) -> Pane<'static> {
    pane(3, region, Layer::EDGE.0, PaneContent::Edge(face))
}

#[test]
fn an_edge_is_one_rounded_outline_around_its_cells_in_its_face() {
    let mut scene = Scene::new(LIMITS, theme());
    build(
        &mut scene,
        &[edge(rect(1, 2, 3, 4), Face::PaneEdgeFocused)],
        &mut FakeAtlas::default(),
    );
    let [rounded] = scene.rounded() else {
        panic!("{:?}", scene.rounded());
    };
    // Cells are 10 x 20 px from a margin of 8 px: one point is 20 / 16 px, and 6 of them
    // round to 8.
    assert_eq!(rounded.rect, [28.0, 28.0, 40.0, 60.0]);
    assert_eq!(rounded.radii, [8.0; 4]);
    assert_eq!(rounded.fill, [0.0; 4]);
    assert_eq!(rounded.shadow, [0.0; 4]);
    assert_eq!(rounded.outline, theme().foreground(Face::PaneEdgeFocused));
    assert_eq!(rounded.params[0], 1.0, "one pixel wide");
    // Its quad reaches two pixels past the cells, for the outline.
    assert_eq!(rounded.bounds, [26.0, 26.0, 70.0, 90.0]);
    assert!(scene.rects().is_empty() && scene.quads().is_empty());
}

#[test]
fn an_edge_in_another_face_takes_that_face_s_colour() {
    let mut scene = Scene::new(LIMITS, theme());
    build(
        &mut scene,
        &[edge(rect(0, 0, 2, 2), Face::PaneEdge)],
        &mut FakeAtlas::default(),
    );
    let colours: Vec<_> = scene.rounded().iter().map(|r| r.outline).collect();
    assert_eq!(colours, [theme().foreground(Face::PaneEdge)]);
}

#[test]
fn a_header_s_pill_fills_its_row_and_reaches_past_its_cells_across() {
    let mut scene = Scene::new(LIMITS, theme());
    let pill = pane(
        4,
        rect(1, 2, 1, 4),
        Layer::TILED.0,
        PaneContent::Pill(Face::Modeline),
    );
    build(&mut scene, &[pill], &mut FakeAtlas::default());
    let [rounded] = scene.rounded() else {
        panic!("{:?}", scene.rounded());
    };
    // Its cells are at x 28 and y 28, 40 x 20 px; 6 points round to 8 px across, and its corners'
    // 5 to 6.
    assert_eq!(rounded.rect, [20.0, 28.0, 56.0, 20.0]);
    assert_eq!(rounded.radii, [6.0; 4]);
    assert_eq!(rounded.fill, theme().background(Face::Modeline));
    assert_eq!((rounded.outline, rounded.shadow), ([0.0; 4], [0.0; 4]));
    assert_eq!(rounded.bounds, [20.0, 28.0, 76.0, 48.0], "kept to its row");
}

#[test]
fn under_cards_an_edge_is_at_its_window_s_origin_and_around_its_padding() {
    use oso_core::frame::Cards;

    use crate::scene::Origins;

    let mut scene = Scene::new(LIMITS, theme());
    let cards = Cards {
        gap: 12,
        padding: 8,
    };
    // The window's cells from (1, 2) start at (40, 30) on its grid: its cell (0, 0) is at
    // (40 - 2 * 10, 30 - 1 * 20).
    let origins = [(rect(1, 2, 3, 4), [20, 10])];
    let origins = Origins {
        cells: &origins,
        floats: [12, 12],
    };
    scene.place(Some(cards), origins);
    build(
        &mut scene,
        &[edge(rect(1, 2, 3, 4), Face::PaneEdge)],
        &mut FakeAtlas::default(),
    );
    let [rounded] = scene.rounded() else {
        panic!("{:?}", scene.rounded());
    };
    // The cells are 40 x 60 px at (40, 30), and the edge 8 px outside them.
    assert_eq!(rounded.rect, [32.0, 22.0, 56.0, 76.0]);
}
