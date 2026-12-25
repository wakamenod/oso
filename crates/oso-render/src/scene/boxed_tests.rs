//! Tests of a pane in a box off its cells (ADR 0301, as amended): its panel is the box, and its
//! lines are in the scaled font from the box's top left.
//!
//! Must not depend on: `capture`, `paint` or a font backend; fake text systems shape.

use oso_core::frame::PixelRect;
use oso_platform::text::{CellMetrics, FontStyle, GlyphBitmap, GlyphKey, ShapedGlyph, TextSystem};

use crate::pane::{Face, FloatFill, Inside, PaneContent, PaneRows, Panel, Span};
use crate::rows::tests::Recorder;
use crate::scene::Scene;
use crate::scene::tests::{FakeAtlas, LIMITS, pane, rect, theme};
use crate::text::TextSystems;

/// A font twice the [`Recorder`]'s: cells 20 × 40 px.
#[derive(Default)]
struct Large(Recorder);

impl TextSystem for Large {
    fn metrics(&self) -> CellMetrics {
        CellMetrics {
            width: 20.0,
            height: 40.0,
            ascent: 32.0,
            descent: 8.0,
            above: 0.0,
            below: 0.0,
        }
    }

    fn shape(&mut self, text: &str, style: FontStyle, out: &mut Vec<ShapedGlyph>) {
        self.0.shape(text, style, out);
    }

    fn rasterize(&mut self, key: GlyphKey) -> Option<GlyphBitmap> {
        self.0.rasterize(key)
    }
}

#[test]
fn a_boxed_pane_has_its_panel_on_the_box_and_its_lines_in_the_scaled_cells() {
    let span = |text| {
        [Span {
            text,
            face: Face::Text,
        }]
    };
    let (first, second) = (span("ab"), span("c"));
    let lines: [&[Span<'_>]; 2] = [&first, &second];
    let built = |at: [f32; 2]| {
        let cells = rect(1, 1, 8, 12);
        let mut toast = pane(0, cells, 0, PaneContent::Lines(&lines));
        toast.panel = Some(Panel {
            cells,
            field: None,
            field_room: cells,
            keys: &[],
            selected: None,
            marked: None,
            fill: FloatFill::Surface,
            edge: Face::FloatEdge,
            chips: &[],
            inside: Inside::NONE,
        });
        toast.rows = PaneRows::Boxed(PixelRect {
            x: at[0],
            y: at[1],
            width: 40.0,
            height: 80.0,
        });
        let mut scene = Scene::new(LIMITS, theme());
        let systems = &mut TextSystems {
            base: &mut Recorder::default(),
            scaled: &mut Large::default(),
        };
        scene.build(&[toast], systems, &mut FakeAtlas::default());
        let quads: Vec<_> = scene.quads().iter().map(|quad| quad.position()).collect();
        (quads, scene.rounded()[0].rect)
    };
    let (quads, panel) = built([33.0, 47.0]);
    // From the frame's cell (0, 0), 8 px in.
    assert_eq!(panel, [41.0, 55.0, 40.0, 80.0]);
    let [a, b, c] = quads[..] else {
        panic!("three glyphs: {quads:?}");
    };
    assert_eq!(
        [b[0] - a[0], b[1] - a[1]],
        [20.0, 0.0],
        "a scaled cell across"
    );
    assert_eq!([c[0] - a[0], c[1] - a[1]], [0.0, 40.0], "a scaled row down");
    assert!(a[0] >= 41.0 && a[1] >= 55.0, "in the box: {a:?}");
    let (moved, _) = built([36.0, 52.0]);
    assert_eq!(moved[0], [a[0] + 3.0, a[1] + 5.0], "to the pixel");
}

#[test]
fn a_header_s_row_is_on_its_larger_name_s_baseline_and_its_pill_is_the_box() {
    let line = [Span {
        text: "a",
        face: Face::Text,
    }];
    let lines: [&[Span<'_>]; 1] = [&line];
    let at = |y: f32, height: f32| {
        PaneRows::Boxed(PixelRect {
            x: 0.0,
            y,
            width: 40.0,
            height,
        })
    };
    let drawn = |rows: PaneRows<'_>, content| {
        let mut header = pane(0, rect(2, 0, 1, 12), 0, content);
        header.rows = rows;
        let mut scene = Scene::new(LIMITS, theme());
        let systems = &mut TextSystems {
            base: &mut Recorder::default(),
            scaled: &mut Large::default(),
        };
        scene.build(&[header], systems, &mut FakeAtlas::default());
        let glyph = scene.quads().first().map(|quad| quad.position()[1]);
        (glyph, scene.rounded().first().map(|pill| pill.rect))
    };
    let glyph = |rows| drawn(rows, PaneContent::Lines(&lines)).0.unwrap();
    let on_grid = glyph(PaneRows::Grid);
    // The row's top is 40 px down the grid; the name's row is 25 px above that.
    let name = glyph(at(15.0, 40.0));
    let row = glyph(PaneRows::OnBaseline(25));
    let ascents = 32.0 - Recorder::default().metrics().ascent;
    assert_eq!(row - on_grid, ascents - 25.0);
    assert_eq!(
        row, name,
        "a glyph of either font is as far above its baseline"
    );
    let (_, pill) = drawn(at(10.0, 50.0), PaneContent::Pill(Face::Modeline));
    let [_, top, _, height] = pill.unwrap();
    assert_eq!((top, height), (18.0, 50.0));
}
