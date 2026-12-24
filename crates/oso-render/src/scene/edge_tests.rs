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
    assert_eq!(rounded.params[0], 2.0, "1.5 points");
    // Its quad reaches a pixel past the outline, for its antialiasing.
    assert_eq!(rounded.bounds, [25.0, 25.0, 71.0, 91.0]);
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
    let [rounded] = scene.rounded() else {
        panic!("{:?}", scene.rounded());
    };
    assert_eq!(rounded.outline, theme().foreground(Face::PaneEdge));
    assert_eq!(rounded.params[0], 1.0, "one pixel");
}

/// Of two edges, the first pane's is drawn last, over the other's: the app pushes the one of the
/// window in use first, so that no other cuts it (ADR 0326).
#[test]
fn the_first_edge_is_drawn_over_the_others() {
    let mut scene = Scene::new(LIMITS, theme());
    let under = Pane {
        id: crate::pane::PaneId(4),
        ..edge(rect(0, 4, 2, 2), Face::PaneEdge)
    };
    let panes = [edge(rect(0, 0, 2, 4), Face::PaneEdgeFocused), under];
    build(&mut scene, &panes, &mut FakeAtlas::default());
    let widths: Vec<_> = scene.rounded().iter().map(|r| r.params[0]).collect();
    assert_eq!(widths, [1.0, 2.0], "in the order they are drawn");
}

/// The focused edge follows the font's size, and reaches no further than a card's padding, into
/// which it goes where cards have no gap (ADR 0326).
#[test]
fn the_focused_edge_follows_the_font_and_stays_within_the_padding() {
    use crate::scene::panel::edge_width;
    // A point at 13 pt at scale 1 and 2, and at 8 and 32 pt.
    for (pt, line) in [(1.0, 2.0), (1.94, 3.0), (0.6, 1.0), (4.7, 7.0)] {
        assert_eq!(edge_width(Face::PaneEdgeFocused, pt), line, "{pt}");
        assert_eq!(edge_width(Face::PaneEdge, pt), 1.0);
        assert_eq!(edge_width(Face::FloatEdge, pt), 1.0);
    }
    let cards = oso_core::frame::Cards {
        gap: 0,
        padding: 1,
        sides: 1,
    };
    let origins = [(rect(1, 2, 3, 4), [20, 10])];
    let mut scene = Scene::new(LIMITS, theme());
    scene.place(Some(cards), crate::scene::Origins { cells: &origins });
    build(
        &mut scene,
        &[edge(rect(1, 2, 3, 4), Face::PaneEdgeFocused)],
        &mut FakeAtlas::default(),
    );
    assert_eq!(scene.rounded()[0].params[0], 1.0, "the padding's");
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
        sides: 8,
    };
    // The window's cells from (1, 2) start at (40, 30) on its grid: its cell (0, 0) is at
    // (40 - 2 * 10, 30 - 1 * 20).
    let origins = [(rect(1, 2, 3, 4), [20, 10])];
    let origins = Origins { cells: &origins };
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

/// A float's panel over rows 4 to 9 from column 2, its words' chips on its edges (ADR 0315): a
/// source's pill on the top edge and the keys' tab on the bottom edge, its edge in `edge`.
fn edged_panel(edge: Face, chips: &[crate::pane::EdgeChip]) -> Pane<'_> {
    use crate::pane::{FloatFill, Panel};
    Pane {
        panel: Some(Panel {
            cells: rect(4, 2, 6, 20),
            field: None,
            field_room: rect(0, 0, 0, 0),
            keys: &[],
            selected: None,
            marked: None,
            fill: FloatFill::Prompt,
            edge,
            chips,
            inside: crate::pane::Inside::NONE,
        }),
        ..pane(
            3,
            rect(0, 0, 16, 30),
            Layer::FLOAT.0,
            PaneContent::Lines(&[]),
        )
    }
}

#[test]
fn a_float_s_edge_chips_are_centred_on_its_edges_and_its_edge_takes_its_face() {
    use crate::pane::{Edge, EdgeChip, FloatFill};
    let chips = [
        EdgeChip {
            cells: rect(4, 4, 1, 6),
            edge: Edge::Top,
            pill: Some(Face::SessionAlertLit),
        },
        EdgeChip {
            cells: rect(9, 4, 1, 8),
            edge: Edge::Bottom,
            pill: None,
        },
    ];
    let mut scene = Scene::new(LIMITS, theme());
    let panes = [edged_panel(Face::SessionAlert, &chips)];
    build(&mut scene, &panes, &mut FakeAtlas::default());
    let [body, source, keys] = scene.rounded() else {
        panic!("{:?}", scene.rounded());
    };
    let theme = theme();
    assert_eq!(body.outline, theme.foreground(Face::SessionAlert));
    // Cells are 10 x 20 px from a margin of 8 px: row 4 starts at y 88, and its chip is half a
    // row higher, on the panel's top edge; 6 points round to 8 px across.
    assert_eq!(source.rect, [40.0, 78.0, 76.0, 20.0]);
    assert_eq!(source.fill, theme.background(Face::SessionAlertLit));
    assert_eq!(source.outline, [0.0; 4]);
    // The keys' tab is half a row lower than row 9, on the bottom edge, in the panel's fill, its
    // edge in the panel's: drawn only from the panel's edge down, so that the edge goes around
    // the words.
    assert_eq!(keys.rect, [40.0, 198.0, 96.0, 20.0]);
    assert_eq!(keys.fill, theme.float_fill(FloatFill::Prompt));
    assert_eq!(keys.outline, theme.foreground(Face::SessionAlert));
    let panel_bottom = 8.0 + 10.0 * 20.0;
    assert_eq!(keys.bounds[1], panel_bottom - 1.0);
}

#[test]
fn a_chip_on_the_frame_s_top_row_stays_on_its_cells() {
    use crate::pane::{Edge, EdgeChip, PaneRows};
    let chips = [EdgeChip {
        cells: rect(0, 4, 1, 6),
        edge: Edge::Top,
        pill: Some(Face::Modeline),
    }];
    let panel = Pane {
        panel: edged_panel(Face::FloatEdge, &chips)
            .panel
            .map(|panel| crate::pane::Panel {
                cells: rect(0, 2, 6, 20),
                ..panel
            }),
        ..pane(
            3,
            rect(0, 0, 16, 30),
            Layer::FLOAT.0,
            PaneContent::Lines(&[]),
        )
    };
    let mut scene = Scene::new(LIMITS, theme());
    build(&mut scene, &[panel], &mut FakeAtlas::default());
    let [_, title] = scene.rounded() else {
        panic!("{:?}", scene.rounded());
    };
    assert_eq!(
        title.rect[1], 8.0,
        "on its row, as the float hangs from the surface's edge"
    );
    // Words on an edge move as their chips do.
    assert_eq!(PaneRows::OnEdge(Edge::Top).down(0, (20.0, 1.0)), 0.0);
    assert_eq!(PaneRows::OnEdge(Edge::Top).down(4, (20.0, 1.0)), -10.0);
    assert_eq!(PaneRows::OnEdge(Edge::Bottom).down(9, (20.0, 1.0)), 10.0);
}

/// A composer's box is drawn a third of a row inside its cells at the top and the bottom, on the
/// text's background, at any row height, over all its cells in that background, so that no row it
/// lies over shows cut in half; and the row under its text a fifth of a row down, which stays inside
/// the box (ADR 0308, as amended).
#[test]
fn a_composer_s_box_is_inside_its_cells_and_its_lowered_row_inside_the_box() {
    use crate::pane::{FloatFill, PaneRows};
    let built = |fill| {
        let mut pane = edged_panel(Face::PaneEdge, &[]);
        if let Some(panel) = &mut pane.panel {
            panel.fill = fill;
        }
        let mut scene = Scene::new(LIMITS, theme());
        build(&mut scene, &[pane], &mut FakeAtlas::default());
        scene.rounded().to_vec()
    };
    let (content, composer) = (built(FloatFill::Content), built(FloatFill::Composer));
    let ([whole], [under, inside]) = (&content[..], &composer[..]) else {
        panic!("{content:?} {composer:?}");
    };
    assert_eq!((under.rect, under.radii), (whole.rect, [0.0; 4]));
    assert_eq!([under.fill, inside.fill], [whole.fill; 2]);
    assert_eq!((under.outline, under.shadow), ([0.0; 4], [0.0; 4]));
    // Rows of 20 px.
    let [x, y, width, height] = whole.rect;
    assert_eq!(inside.rect, [x, y + 7.0, width, height - 14.0]);
    for height in [13.0, 16.0, 20.0, 33.0, 47.0_f32] {
        let (down, inset) = (
            PaneRows::Lowered.down(9, (height, 1.0)),
            (height / 3.0).round(),
        );
        assert!(down > 0.0 && down < height - inset, "{height}");
    }
}
