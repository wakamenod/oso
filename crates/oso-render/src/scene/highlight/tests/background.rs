//! Tests of a fill in the background's own colour, as behind a description's code (ADR 0351).
//!
//! Must not depend on: `capture`, `paint` or a font backend.

use oso_core::buffer::Buffer;
use oso_core::frame::CellRect;
use oso_core::syntax::Highlight;

use super::{Look, faces, highlights, view};
use crate::pane::Face;
use crate::scene::Scene;
use crate::scene::tests::{FakeAtlas, LIMITS, build, pane, rect, theme};

/// Code in a description has the background's own fill behind it (ADR 0351), and its colours.
#[test]
fn text_keeps_its_highlights_on_a_fill_of_the_background() {
    let text = "abcd";
    let buffer = Buffer::from_text("t", text);
    let runs = highlights(text, &[(0..text.len(), Highlight::Keyword)]);
    let (band, region) = ([rect(0, 0, 1, 9)], [rect(0, 2, 1, 1)]);
    let fills: [(Face, &[CellRect]); 2] = [(Face::Text, &band), (Face::Region, &region)];
    let look = Look {
        highlights: Some(&runs),
        fills: &fills,
        ..Look::default()
    };
    let mut scene = Scene::new(LIMITS, theme());
    let content = view(&buffer, 1, look);
    build(
        &mut scene,
        &[pane(0, rect(0, 0, 1, 20), 0, content)],
        &mut FakeAtlas::default(),
    );
    let (k, t) = (Face::SyntaxKeyword, Face::Text);
    assert_eq!(faces(&scene), [k, k, t, k]);
}
