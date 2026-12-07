//! Tests of a mark drawn as an image in rows that are no buffer's (ADR 0231): only a named
//! span's, in the span's face, spilling into a plain space after it only on the pane's
//! background.
//!
//! Must not depend on: `capture`, `paint` or a font backend; a fake text system shapes.

use crate::pane::{Face, MarkedLines, PaneContent, Span};
use crate::scene::Scene;
use crate::scene::tests::{FakeAtlas, LIMITS, build, pane, rect, theme};
use crate::sprite::{GlyphRef, Sprite};

/// What the atlas is asked for, and the quads' colours, drawing one row of `spans` with
/// `marks` named.
fn draw(spans: &[Span<'_>], marks: &[(usize, usize)]) -> (Vec<GlyphRef>, Vec<[f32; 4]>) {
    let lines: [&[Span<'_>]; 1] = [spans];
    let content = PaneContent::MarkedLines(MarkedLines {
        lines: &lines,
        marks,
    });
    let mut scene = Scene::new(LIMITS, theme());
    let mut atlas = FakeAtlas::default();
    build(
        &mut scene,
        &[pane(0, rect(0, 0, 1, 20), 0, content)],
        &mut atlas,
    );
    let colours = scene.quads().iter().map(|quad| quad.color()).collect();
    (atlas.looked_up, colours)
}

/// A modeline's count: its mark in its face, the space after it on the pane's background.
#[test]
fn a_named_mark_draws_in_its_spans_face_and_spills_over_a_plain_space() {
    let spans = [
        Span {
            text: "⚠ 2  ",
            face: Face::SessionAlert,
        },
        Span {
            text: "name",
            face: Face::Modeline,
        },
    ];
    let (looked_up, colours) = draw(&spans, &[(0, 0)]);
    assert!(looked_up.contains(&GlyphRef::Sprite(Sprite::Alert, 2)));
    assert_eq!(colours[0], theme().foreground(Face::SessionAlert));
    // Not named, the same row draws its character.
    let (looked_up, _) = draw(&spans, &[]);
    assert!(looked_up.iter().all(|key| matches!(key, GlyphRef::Font(_))));
}

/// A switch's row: a mark, then a space in the float's face, which draws on the pane's
/// background too, so the mark spills there.
#[test]
fn a_mark_spills_over_a_space_of_another_span_on_the_panes_background() {
    let spans = [
        Span {
            text: "▶",
            face: Face::SessionWorking,
        },
        Span {
            text: " ",
            face: Face::Float,
        },
        Span {
            text: "Fix",
            face: Face::Float,
        },
    ];
    let (looked_up, _) = draw(&spans, &[(0, 0)]);
    assert!(looked_up.contains(&GlyphRef::Sprite(Sprite::Working, 2)));
}

/// A mark keeps its own cell before a space whose span fills its cells in another background,
/// before a character, and at the row's end.
#[test]
fn a_mark_keeps_its_cell_where_the_space_is_filled_or_there_is_none() {
    let filled = [
        Span {
            text: "●",
            face: Face::SessionDone,
        },
        Span {
            text: " x",
            face: Face::DiffAdded,
        },
    ];
    let before_a_character = [Span {
        text: "●x",
        face: Face::SessionDone,
    }];
    let alone = [Span {
        text: "●",
        face: Face::SessionDone,
    }];
    for spans in [&filled[..], &before_a_character, &alone] {
        let (looked_up, _) = draw(spans, &[(0, 0)]);
        assert!(looked_up.contains(&GlyphRef::Sprite(Sprite::Done, 1)));
        assert!(!looked_up.contains(&GlyphRef::Sprite(Sprite::Done, 2)));
    }
}
