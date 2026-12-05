//! Tests of a mark drawn as an image (ADR 0231) in a view's highlights: it takes its
//! character's colour, and the lit beat's.
//!
//! Must not depend on: `capture`, `paint` or a font backend; a fake text system shapes.

use oso_core::buffer::Buffer;
use oso_core::frame::CellRect;
use oso_core::syntax::Highlight;

use super::{Look, faces, highlights};
use crate::pane::{Face, PaneContent};
use crate::scene::Scene;
use crate::scene::tests::{FakeAtlas, LIMITS, build, pane, rect, theme};
use crate::sprite::{GlyphRef, RowMarks, Sprite, Sprites};

/// A view of `buffer` at `revision`, as [`super::view`] gives it, that draws `sprites`' marks
/// as images.
fn view<'a>(
    buffer: &Buffer,
    revision: u64,
    look: Look<'a>,
    sprites: Sprites<'a>,
) -> PaneContent<'a> {
    let PaneContent::Text(text) = super::view(buffer, revision, look) else {
        unreachable!("a text view");
    };
    PaneContent::Text(crate::pane::TextView { sprites, ..text })
}

/// A `*Spaces*` row's mark drawn as an image (ADR 0231) takes its highlight's colour, as its
/// character did, and on the lit beat the inverse face.
#[test]
fn a_mark_drawn_as_an_image_takes_its_characters_colour() {
    let text = " ⚠ ask";
    let buffer = Buffer::from_text("t", text);
    let mark = 1..1 + '⚠'.len_utf8();
    let runs = highlights(text, &[(mark, Highlight::SessionAlert)]);
    let lit_runs = highlights(text, &[(1..text.len(), Highlight::SessionAlertLit)]);
    let lit = [rect(0, 1, 1, 5)];
    let lit_fills: [(Face, &[CellRect]); 1] = [(Face::SessionAlertLit, &lit)];
    let sprites = Sprites {
        placeholders: true,
        row_marks: Some(RowMarks {
            lead: " ",
            marks: "⚠",
        }),
    };
    let mut scene = Scene::new(LIMITS, theme());
    let mut atlas = FakeAtlas::default();
    let region = rect(0, 0, 1, 20);
    let look = Look {
        highlights: Some(&runs),
        ..Look::default()
    };
    build(
        &mut scene,
        &[pane(0, region, 0, view(&buffer, 1, look, sprites))],
        &mut atlas,
    );
    assert!(
        atlas
            .looked_up
            .contains(&GlyphRef::Sprite(Sprite::Alert, 1))
    );
    let (a, t) = (Face::SessionAlert, Face::Text);
    assert_eq!(faces(&scene), [t, a, t, t, t, t]);
    let look = Look {
        highlights: Some(&lit_runs),
        fills: &lit_fills,
        ..Look::default()
    };
    build(
        &mut scene,
        &[pane(0, region, 0, view(&buffer, 1, look, sprites))],
        &mut atlas,
    );
    let l = theme().foreground(Face::SessionAlertLit);
    assert_eq!(scene.quads()[1].color(), l);
}
