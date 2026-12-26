//! Tests that a run's places (ADR 0361) are underlined in their own colour.
//!
//! Must not depend on: `capture`, `paint` or a font backend; fake text systems shape.

use oso_core::buffer::Buffer;
use oso_core::syntax::Highlight;

use super::{Look, highlights, lines, view};
use crate::pane::Face;
use crate::scene::Scene;
use crate::scene::tests::{FakeAtlas, LIMITS, build, pane, rect, theme};

/// A run's place is underlined in its own colour, not a link's (ADR 0361).
#[test]
fn a_runs_places_line_is_in_the_places_colour() {
    let text = "at a.rs:1 b";
    let buffer = Buffer::from_text("t", text);
    let runs = highlights(text, &[(3..9, Highlight::RunPlace)]);
    let mut scene = Scene::new(LIMITS, theme());
    let look = Look {
        highlights: Some(&runs),
        styled: true,
        ..Look::default()
    };
    let panes = [pane(0, rect(1, 0, 1, 20), 0, view(&buffer, 1, look))];
    build(&mut scene, &panes, &mut FakeAtlas::default());
    assert_eq!(lines(&scene, Face::RunPlace), [[38.0, 47.0, 60.0, 1.0]]);
    assert!(lines(&scene, Face::SessionLink).is_empty());
}
