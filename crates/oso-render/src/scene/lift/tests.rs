//! Tests of a float's panes drawn fainter and lower than they are: what moves, what fades, and
//! that a pane beside them, and one in its place, are drawn as before.
//!
//! Must not depend on: the GPU or the app; a fake text system shapes.

use crate::pane::{
    Face, FloatFill, Inside, Layer, Lift, Pane, PaneContent, PaneImage, PaneRows, Panel, Span,
};
use crate::scene::Scene;
use crate::scene::tests::{FakeAtlas, LIMITS, build, pane, rect, theme};

/// Half there, 4 points down: 5 px on rows of 20 px, whose point is 20 / 16.
const HALF: Lift = Lift {
    opacity: 0.5,
    down: 4.0,
    light: None,
};
const DOWN: f32 = 5.0;

fn scene(panes: &[Pane<'_>]) -> Scene {
    let mut scene = Scene::new(LIMITS, theme());
    build(&mut scene, panes, &mut FakeAtlas::default());
    scene
}

/// A float's panel from `row`, with its text over it, both as `lift` says, over a tiled row.
fn float<'a>(row: usize, lines: &'a [&'a [Span<'a>]; 1], lift: Lift) -> [Pane<'a>; 3] {
    let cells = rect(row, 2, 2, 6);
    let mut panel = pane(1, rect(0, 0, 6, 12), 16, PaneContent::Lines(&[]));
    panel.panel = Some(Panel {
        cells,
        inside: Inside::NONE,
        field: None,
        field_room: cells,
        keys: &[],
        selected: None,
        marked: None,
        fill: FloatFill::Surface,
        edge: Face::FloatEdge,
        chips: &[],
    });
    let mut text = pane(2, rect(row, 3, 1, 4), 17, PaneContent::Lines(lines));
    text.background = Some(Face::Float);
    for pane in [&mut panel, &mut text] {
        pane.lift = lift;
    }
    [
        pane(0, rect(5, 0, 1, 12), 0, PaneContent::Lines(lines)),
        panel,
        text,
    ]
}

#[test]
fn a_float_half_there_is_lower_and_fainter_and_what_is_under_it_is_as_it_was() {
    let spans = [Span {
        text: "ab",
        face: Face::Text,
    }];
    let lines: [&[Span<'_>]; 1] = [&spans];
    let still = scene(&float(2, &lines, Lift::NONE));
    let moving = scene(&float(2, &lines, HALF));
    assert_eq!(still.layers(), moving.layers());

    let (tiled, own) = (still.layers()[0].quads.clone(), still.quads().len());
    for index in 0..own {
        let (was, is) = (still.quads()[index], moving.quads()[index]);
        if tiled.contains(&(index as u32)) {
            assert_eq!(was, is, "a tiled glyph");
            continue;
        }
        let [x, y] = was.position();
        assert_eq!(is.position(), [x, y + DOWN]);
        assert_eq!((is.size(), is.uv()), (was.size(), was.uv()));
        assert!((is.color[3] - was.color[3] / 2.0).abs() < 1e-6);
    }
    let (was, is) = (still.rects()[0], moving.rects()[0]);
    assert_eq!(is.position, [was.position[0], was.position[1] + DOWN]);
    assert_eq!(is.size, was.size);
    assert!((is.color[3] - was.color[3] / 2.0).abs() < 1e-6);

    let (was, is) = (still.rounded()[0], moving.rounded()[0]);
    assert_eq!(is.rect[1], was.rect[1] + DOWN);
    assert_eq!(is.rect[3], was.rect[3]);
    // The shadow with the fill, by the shader, so that none shows through the panel.
    assert_eq!((is.fill, is.shadow), (was.fill, was.shadow));
    assert_eq!((was.params[3], is.params[3]), (0.0, 0.5));
}

#[test]
fn a_float_on_the_top_row_stays_at_the_surface_s_edge_and_grows() {
    let lines: [&[Span<'_>]; 1] = [&[]];
    let was = scene(&float(0, &lines, Lift::NONE)).rounded()[0];
    let is = scene(&float(0, &lines, HALF)).rounded()[0];
    assert_eq!((was.rect[1], is.rect[1]), (0.0, 0.0));
    assert_eq!(is.rect[3], was.rect[3] + DOWN);
    assert_eq!((is.bounds[1], is.bounds[3]), (0.0, was.bounds[3] + DOWN));
}

#[test]
fn a_picture_fades_in_its_instance() {
    let image = PaneImage {
        id: 1,
        version: 1,
        keep: false,
        width: 2,
        height: 2,
        pixels: vec![255u8; 16].into(),
    };
    let icons = [Some(image)];
    let drawn = |lift| {
        let mut icon = pane(0, rect(1, 1, 1, 2), 17, PaneContent::Icons(&icons));
        icon.lift = lift;
        scene(&[icon]).images()[0].instance
    };
    let (was, is) = (drawn(Lift::NONE), drawn(HALF));
    assert_eq!(is.rect[1], was.rect[1] + DOWN);
    assert_eq!((was.back[3], is.back[3]), (0.0, 0.5));
}

/// The offset is on top of what places a pane's rows, as a float at point off the grid.
#[test]
fn a_shifted_float_moves_from_where_it_is() {
    let spans = [Span {
        text: "a",
        face: Face::Text,
    }];
    let lines: [&[Span<'_>]; 1] = [&spans];
    let at = |lift| {
        let mut popup = pane(0, rect(1, 1, 1, 2), 17, PaneContent::Lines(&lines));
        (popup.rows, popup.lift, popup.layer) = (PaneRows::Shifted(7), lift, Layer(17));
        scene(&[popup]).quads()[0].position()[1]
    };
    assert_eq!(at(HALF), at(Lift::NONE) + DOWN);
}

/// The light is one box more, on the panel's edge, and nothing else of the frame differs.
#[test]
fn a_light_is_a_box_more_on_the_panels_edge() {
    let spans = [Span {
        text: "ab",
        face: Face::Text,
    }];
    let lines: [&[Span<'_>]; 1] = [&spans];
    let still = scene(&float(2, &lines, Lift::NONE));
    let light = Lift {
        light: Some(0.5),
        ..Lift::NONE
    };
    let [under, mut panel, text] = float(2, &lines, Lift::NONE);
    panel.lift = light;
    let lit = scene(&[under, panel, text]);
    let (before, after) = (still.rounded(), lit.rounded());
    assert_eq!(after.len(), before.len() + 1);
    assert_eq!(after[..before.len()], *before);
    let (edge, light) = (&before[0], &after[before.len()]);
    assert_eq!((light.rect, light.radii), (edge.rect, edge.radii));
    assert_eq!((light.fill, light.shadow[3]), ([0.0; 4], 0.0));
    let (front, tail) = theme().composer_light();
    assert_eq!(light.outline, front);
    assert_eq!(light.shadow[..3], tail[..3]);
    assert!(light.params[2] < 0.0);
}

/// A composer that grows by a line as its light runs, or whose window gets another size: the light is
/// on the edge as it is now, as far along its way as before.
#[test]
fn a_light_goes_on_along_the_edge_of_a_panel_that_grew() {
    let spans = [Span {
        text: "ab",
        face: Face::Text,
    }];
    let lines: [&[Span<'_>]; 1] = [&spans];
    let lit = |rows: usize, columns: usize| {
        let [under, mut panel, text] = float(2, &lines, Lift::NONE);
        panel.lift.light = Some(0.5);
        if let Some(panel) = &mut panel.panel {
            panel.cells = rect(2, 2, rows, columns);
        }
        let scene = scene(&[under, panel, text]);
        let rounded = scene.rounded();
        let (edge, light) = (rounded[0], rounded[rounded.len() - 1]);
        assert_eq!((light.rect, light.bounds), (edge.rect, edge.bounds));
        light
    };
    let (before, taller, narrower) = (lit(2, 6), lit(3, 6), lit(2, 5));
    assert!(taller.rect[3] > before.rect[3] && narrower.rect[2] < before.rect[2]);
    assert_eq!(taller.params, before.params);
    assert_eq!(narrower.params, before.params);
}
