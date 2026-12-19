//! Tests that a scaled line's row (ADR 0246) draws its link's underline and its struck text's
//! line as thick as its own font's and on its own pixels, and a base row's as before.
//!
//! Must not depend on: `capture`, `paint` or a font backend; fake text systems shape.

use oso_core::buffer::{Buffer, Mode};
use oso_core::editor::Editor;
use oso_core::frame::PixelGrid;
use oso_core::syntax::Highlight;
use oso_core::window::{Screen, ViewSize};
use oso_platform::text::{CellMetrics, FontStyle, GlyphBitmap, GlyphKey, ShapedGlyph, TextSystem};

use super::{Look, highlights, lines, view};
use crate::pane::{Face, PaneContent, TextView};
use crate::rows::tests::Recorder;
use crate::scene::Scene;
use crate::scene::tests::{FakeAtlas, LIMITS, pane, rect, theme};
use crate::text::TextSystems;

/// A font twice the [`Recorder`]'s: cells 20 × 40 px, whose lines are 3 px thick.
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
fn a_scaled_rows_underline_and_strike_are_as_thick_as_its_font_and_on_its_pixels() {
    let text = "body link\n* a link +gone+\n";
    let mut buffer = Buffer::from_text("notes.org", text);
    assert!(buffer.set_mode(Mode::Org));
    let mut editor = Editor::with_buffer(buffer);
    editor.set_pixel_grid(PixelGrid::new(10.0, 20.0).with_scaled(20.0, 40.0));
    editor.set_view_size(ViewSize::new(5, 40));
    let id = editor.window().buffer();
    editor.org_opened(id);
    let mut screen = Screen::default();
    editor.screen(&mut screen);
    assert!(!screen.rows()[0].scaled && screen.rows()[1].scaled);
    let runs = highlights(
        text,
        &[
            (5..9, Highlight::SessionLink),
            (14..18, Highlight::SessionLink),
            (19..25, Highlight::Strike),
        ],
    );
    let buffer = editor.current().1;
    let look = Look {
        highlights: Some(&runs),
        styled: true,
        ..Look::default()
    };
    let PaneContent::Text(view) = view(buffer, buffer.revision(), look) else {
        unreachable!("a text view");
    };
    let content = PaneContent::Text(TextView {
        screen: &screen,
        ..view
    });
    let mut scene = Scene::new(LIMITS, theme());
    let (mut base, mut scaled) = (Recorder::default(), Large::default());
    let systems = &mut TextSystems {
        base: &mut base,
        scaled: &mut scaled,
    };
    let panes = [pane(0, rect(0, 0, 5, 40), 0, content)];
    scene.build(&panes, systems, &mut FakeAtlas::default());
    // From the 8 px margin: the body's row 20 px tall in cells 10 px wide, its link's line 1 px
    // thick at its bottom, as before; the heading's row below it 40 px tall in cells 20 px
    // wide, its link's line 3 px thick at its bottom.
    assert_eq!(
        lines(&scene, Face::SessionLink),
        [[58.0, 27.0, 40.0, 1.0], [88.0, 65.0, 80.0, 3.0]]
    );
    // The strike, 3 px through the middle of the heading's row, on a whole pixel.
    assert_eq!(lines(&scene, Face::OrgStrike), [[188.0, 47.0, 120.0, 3.0]]);
}
