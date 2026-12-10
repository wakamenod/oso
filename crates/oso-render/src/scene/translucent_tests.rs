//! Tests of the fills that stand for the default background while it is translucent (ADR 0257):
//! in the tiled layer they are left to the clear, and every other fill stays.
//!
//! Must not depend on: `capture`, `paint` or a font backend; a fake text system shapes.

use crate::pane::{
    Face, GridCell, GridColor, GridRow, GridStyle, GridView, Layer, Pane, PaneContent, Span,
};
use crate::scene::Scene;
use crate::scene::tests::{FakeAtlas, LIMITS, build, pane, rect, theme};

/// A rectangle's place, size and colour.
type Drawn = ([f32; 2], [f32; 2], [f32; 4]);

/// The rectangles of `panes` drawn with the default background at `alpha`.
fn rects_at(panes: &[Pane<'_>], alpha: f32) -> Vec<Drawn> {
    let mut scene = Scene::new(LIMITS, theme());
    scene.set_default_alpha(alpha);
    build(&mut scene, panes, &mut FakeAtlas::default());
    (scene.rects().iter())
        .map(|rect| (rect.position, rect.size, rect.color))
        .collect()
}

fn paper() -> [f32; 4] {
    theme().background(Face::Text)
}

/// The fill of the frame's cells `(row, column, rows, columns)` in the text's background. Cells
/// are 10 x 20 px from a margin of 8 px.
fn text_fill((row, column, rows, columns): (usize, usize, usize, usize)) -> Drawn {
    let at = |cells: usize, size: f32| 8.0 + cells as f32 * size;
    (
        [at(column, 10.0), at(row, 20.0)],
        [columns as f32 * 10.0, rows as f32 * 20.0],
        paper(),
    )
}

fn cell(ch: char) -> GridCell {
    GridCell {
        ch,
        fg: GridColor::Default,
        bg: GridColor::Default,
        underline_color: GridColor::Default,
        style: GridStyle::default(),
    }
}

fn grid<'a>(rows: &'a [GridRow<'a>]) -> PaneContent<'a> {
    PaneContent::Grid(GridView {
        id: 7,
        rows,
        cursor: None,
        preedit: None,
        preedit_at: (0, 0),
    })
}

fn row(cells: &[GridCell]) -> GridRow<'_> {
    GridRow {
        generation: 1,
        cells,
        text: "",
        graphemes: &[],
    }
}

#[test]
fn a_tiled_terminal_leaves_its_default_background_to_the_clear() {
    let cells = [cell('a'), cell('b')];
    let rows = [row(&cells)];
    let panes = [pane(0, rect(0, 0, 2, 4), 0, grid(&rows))];
    let whole = text_fill((0, 0, 2, 4));
    assert!(rects_at(&panes, 1.0).contains(&whole));
    let translucent = rects_at(&panes, 0.6);
    assert!(!translucent.contains(&whole), "{translucent:?}");
    assert!(translucent.iter().all(|rect| rect.2 != paper()));
}

#[test]
fn a_floats_terminal_keeps_its_default_background() {
    let cells = [cell('a')];
    let rows = [row(&cells)];
    for layer in [Layer::FLOAT, Layer::FLOAT_CONTENT] {
        let panes = [pane(0, rect(0, 0, 2, 4), layer.0, grid(&rows))];
        assert!(rects_at(&panes, 0.6).contains(&text_fill((0, 0, 2, 4))));
    }
}

#[test]
fn a_terminals_cells_of_their_own_colour_stay_filled() {
    let cells = [
        GridCell {
            bg: GridColor::Face(Face::TerminalColor4),
            ..cell('a')
        },
        GridCell {
            bg: GridColor::Rgb([0, 0, 255]),
            ..cell('b')
        },
        GridCell {
            style: GridStyle::INVERSE,
            ..cell('c')
        },
        GridCell {
            style: GridStyle::SELECTED,
            ..cell('d')
        },
        cell('e'),
    ];
    let rows = [row(&cells)];
    let panes = [pane(0, rect(0, 0, 1, 5), 0, grid(&rows))];
    let opaque = rects_at(&panes, 1.0);
    let translucent = rects_at(&panes, 0.6);
    // Only the whole pane's fill is gone: each cell of its own colour keeps its rectangle.
    let whole = text_fill((0, 0, 1, 5));
    let kept: Vec<_> = opaque.into_iter().filter(|rect| *rect != whole).collect();
    assert_eq!(translucent, kept);
    assert_eq!(kept.len(), 4, "{kept:?}");
}

#[test]
fn a_divider_and_a_footer_leave_their_background_to_the_clear() {
    let footer: [&[Span<'_>]; 1] = [&[Span {
        text: "footer",
        face: Face::Text,
    }]];
    let panes = [
        Pane {
            background: Some(Face::Text),
            ..pane(0, rect(0, 4, 2, 1), 0, PaneContent::Divider)
        },
        Pane {
            background: Some(Face::Text),
            ..pane(1, rect(2, 0, 1, 8), 0, PaneContent::Lines(&footer))
        },
    ];
    let fills = [text_fill((0, 4, 2, 1)), text_fill((2, 0, 1, 8))];
    let opaque = rects_at(&panes, 1.0);
    assert!(fills.iter().all(|fill| opaque.contains(fill)), "{opaque:?}");
    let translucent = rects_at(&panes, 0.6);
    assert!(translucent.iter().all(|rect| rect.2 != paper()));
    // The divider's line stays.
    let line = theme().background(Face::Divider);
    assert!(
        translucent
            .iter()
            .any(|rect| rect.2 == line && rect.1[0] == 1.0)
    );
}

#[test]
fn a_composer_rule_leaves_its_text_half_and_keeps_the_other() {
    let within = theme().background(Face::Float);
    assert_ne!(within, paper(), "the test needs the two apart");
    let rule = PaneContent::Rule {
        ink: Face::Prompt,
        above: Face::Text,
        below: Face::Float,
    };
    let panes = [pane(0, rect(1, 0, 1, 8), 0, rule)];
    let colors = |alpha| -> Vec<[f32; 4]> {
        let rects = rects_at(&panes, alpha);
        rects.into_iter().map(|rect| rect.2).collect()
    };
    let ink = theme().foreground(Face::Prompt);
    assert_eq!(colors(1.0), [paper(), within, ink]);
    assert_eq!(colors(0.6), [within, ink]);
}

#[test]
fn fills_in_front_of_the_tiled_layer_or_of_their_own_face_stay() {
    // A page's line over its picture is in front of the tiled layer, as a float's body is.
    let panes = [
        Pane {
            background: Some(Face::Text),
            ..pane(0, rect(0, 0, 1, 4), 1, PaneContent::Lines(&[]))
        },
        Pane {
            background: Some(Face::Text),
            ..pane(1, rect(2, 0, 2, 4), Layer::FLOAT.0, PaneContent::Lines(&[]))
        },
        Pane {
            background: Some(Face::Float),
            ..pane(2, rect(0, 5, 2, 4), 0, PaneContent::Lines(&[]))
        },
    ];
    assert_eq!(rects_at(&panes, 0.6), rects_at(&panes, 1.0));
    assert_eq!(rects_at(&panes, 0.6).len(), 3);
}
