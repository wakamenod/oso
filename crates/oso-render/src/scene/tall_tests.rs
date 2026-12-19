//! Tests of rows taller than their font's own line: what is drawn under text stays as far from its
//! baseline, and what is sized in points stays its size.
//!
//! Must not depend on: `capture`, `paint` or a font backend; fake text systems shape.

use oso_core::buffer::Buffer;
use oso_core::display_map::Preedit;
use oso_core::editor::Editor;
use oso_core::frame::PixelGrid;
use oso_core::window::{Screen, ViewSize};
use oso_platform::text::{CellMetrics, FontStyle, GlyphBitmap, GlyphKey, ShapedGlyph, TextSystem};

use super::tests::{FakeAtlas, LIMITS, build_in, pane, rect, text_view, theme};
use crate::pane::{
    Face, GridCell, GridColor, GridCursor, GridCursorShape, GridRow, GridStyle, GridView,
    PaneContent, TextMarks, TextView,
};
use crate::rows::tests::Recorder;
use crate::scene::Scene;

/// What a [`Tall`] row has above and below the [`Recorder`]'s.
const ABOVE: f32 = 7.0;
const BELOW: f32 = 9.0;

/// The [`Recorder`]'s font in taller rows.
#[derive(Default)]
struct Tall(Recorder);

impl TextSystem for Tall {
    fn metrics(&self) -> CellMetrics {
        let own = self.0.metrics();
        CellMetrics {
            height: own.height + ABOVE + BELOW,
            ascent: own.ascent + ABOVE,
            descent: own.descent + BELOW,
            above: ABOVE,
            below: BELOW,
            ..own
        }
    }

    fn shape(&mut self, text: &str, style: FontStyle, out: &mut Vec<ShapedGlyph>) {
        self.0.shape(text, style, out);
    }

    fn rasterize(&mut self, key: GlyphKey) -> Option<GlyphBitmap> {
        self.0.rasterize(key)
    }
}

/// `content` in one row at the frame's top, in rows of `system`'s.
fn scene_of(content: PaneContent<'_>, system: &mut dyn TextSystem) -> Scene {
    let mut scene = Scene::new(LIMITS, theme());
    let panes = [pane(0, rect(0, 0, 1, 20), 0, content)];
    build_in(&mut scene, &panes, system, &mut FakeAtlas::default());
    scene
}

/// Where the thin lines of `scene` are and how thick, and where its waves are.
fn lines(scene: &Scene) -> Vec<[f32; 2]> {
    let thin = (scene.rects().iter())
        .filter(|rect| rect.size[1] <= 4.0)
        .map(|rect| [rect.position[1], rect.size[1]]);
    let waves = (scene.waves().iter()).map(|wave| [wave.rect[1], wave.rect[3]]);
    thin.chain(waves).collect()
}

/// Checks that `content` draws `count` lines, each `ABOVE` further down in a tall row, as the
/// baseline is, and as thick.
///
/// `content` is given a row's height in pixels, for a window's screen.
fn check(what: &str, content: impl Fn(f32) -> PaneContent<'static>, count: usize) {
    let (mut own, mut tall) = (Recorder::default(), Tall::default());
    let own = lines(&scene_of(content(own.metrics().height), &mut own));
    let tall = lines(&scene_of(content(tall.metrics().height), &mut tall));
    assert_eq!(own.len(), count, "{what}: {own:?}");
    let moved: Vec<_> = own.iter().map(|[y, thick]| [y + ABOVE, *thick]).collect();
    assert_eq!(tall, moved, "{what}");
}

/// A terminal's cell of `x` in `style`.
fn cell(style: GridStyle) -> GridCell {
    GridCell {
        ch: 'x',
        fg: GridColor::Default,
        bg: GridColor::Default,
        underline_color: GridColor::Default,
        style,
    }
}

/// A terminal's one row of four cells in `style`, with its `cursor` and `preedit`.
fn grid(
    style: GridStyle,
    cursor: Option<GridCursor>,
    preedit: Option<&'static Preedit>,
) -> PaneContent<'static> {
    let row = GridRow {
        generation: 1,
        cells: leak([cell(style); 4]),
        text: "",
        graphemes: &[],
    };
    PaneContent::Grid(GridView {
        id: 7,
        rows: leak([row]),
        cursor,
        preedit,
        preedit_at: (0, 0),
    })
}

/// Kept for the test's life, as the panes borrow it.
fn leak<T>(value: T) -> &'static T {
    Box::leak(Box::new(value))
}

#[test]
fn what_is_drawn_under_text_stays_as_far_from_the_baseline() {
    let (once, twice) = (GridStyle::UNDERLINE, GridStyle::DOUBLE_UNDERLINE);
    check("a terminal's underline", |_| grid(once, None, None), 1);
    check("its double one", |_| grid(twice, None, None), 2);
    let line = Some(GridCursor {
        row: 0,
        column: 1,
        shape: GridCursorShape::Underline,
        hollow: false,
    });
    let plain = GridStyle::default();
    check("its line cursor", |_| grid(plain, line, None), 1);
    let preedit = leak(Preedit::new("xy".to_owned(), Some(0..1)));
    check(
        "a composition's lines",
        |_| grid(plain, None, Some(preedit)),
        2,
    );

    let view = |height| {
        let buffer = Buffer::from_text("t", "let x = 1;");
        let mut editor = Editor::with_buffer(buffer);
        editor.set_pixel_grid(PixelGrid::new(10.0, height));
        editor.set_view_size(ViewSize::new(1, 20));
        let mut screen = Screen::default();
        editor.screen(&mut screen);
        TextView {
            screen: leak(screen),
            ..text_view(&Buffer::from_text("t", "let x = 1;"))
        }
    };
    let words = leak([rect(0, 4, 1, 1)]);
    let underlines = leak([(Face::DiagnosticError, &words[..])]);
    let marked = |height| {
        PaneContent::Text(TextView {
            marks: TextMarks {
                underlines,
                ..TextMarks::NONE
            },
            ..view(height)
        })
    };
    check("a diagnostic's wave", marked, 1);
    let looks = leak([(rect(0, 4, 1, 1), cell(twice))]);
    let copied = |height| {
        PaneContent::Text(TextView {
            looks,
            ..view(height)
        })
    };
    check("a terminal's copy's double underline", copied, 2);
}

#[test]
fn what_is_sized_in_points_is_the_same_size_in_a_taller_row() {
    let radii = |system: &mut dyn TextSystem| {
        let scene = scene_of(PaneContent::Pill(Face::Modeline), system);
        (scene.rounded()[0].radii, scene.rounded()[0].rect[0])
    };
    let own = radii(&mut Recorder::default());
    assert_eq!(own, radii(&mut Tall::default()));
    assert_eq!(Recorder::default().metrics().point(), 20.0 / 16.0);
    assert_eq!(Tall::default().metrics().point(), 20.0 / 16.0);
}
