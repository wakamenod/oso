//! Tests of a window not in use, dimmed (ADR 0298): its glyphs go toward their paper, each face
//! no further than its cap, and its pictures and their marks with them.
//!
//! Must not depend on: `capture`, `paint` or a font backend; a fake text system shapes.

use crate::pane::{
    Face, ImageMark, ImageView, Pane, PaneContent, PaneImage, Placement, Shown, Span,
};
use crate::scene::Scene;
use crate::scene::tests::{FakeAtlas, LIMITS, build, pane, rect, theme};
use crate::theme::{INACTIVE_DIM_MOST, unfocused_ink};

/// The colours of the glyphs `panes` draw.
fn colours(panes: &[Pane<'_>]) -> Vec<[f32; 4]> {
    let mut scene = Scene::new(LIMITS, theme());
    build(&mut scene, panes, &mut FakeAtlas::default());
    scene.quads().iter().map(|quad| quad.color).collect()
}

/// A pane of one line, `ab` as text and `c` as a keyword, dimmed `dim` of the way.
fn dimmed<'a>(spans: &'a [&'a [Span<'a>]], dim: f32) -> Pane<'a> {
    Pane {
        dim,
        ..pane(0, rect(0, 0, 1, 10), 0, PaneContent::Lines(spans))
    }
}

const SPANS: [Span<'static>; 2] = [
    Span {
        text: "ab",
        face: Face::Text,
    },
    Span {
        text: "c",
        face: Face::SyntaxKeyword,
    },
];

/// `face`'s ink `dim` of the way toward its paper, as a window not in use draws it.
fn toward_paper(face: Face, dim: f32) -> [f32; 4] {
    let theme = theme();
    unfocused_ink(theme.foreground(face), theme.background(face), dim)
}

#[test]
fn a_pane_in_use_draws_its_glyphs_in_their_faces_colours() {
    let lines: [&[Span<'_>]; 1] = [&SPANS];
    let theme = theme();
    let (text, keyword) = (
        theme.foreground(Face::Text),
        theme.foreground(Face::SyntaxKeyword),
    );
    assert_eq!(colours(&[dimmed(&lines, 0.0)]), [text, text, keyword]);
}

#[test]
fn a_pane_not_in_use_draws_its_glyphs_toward_their_paper() {
    let lines: [&[Span<'_>]; 1] = [&SPANS];
    let (text, keyword) = (Face::Text, Face::SyntaxKeyword);
    // The default dim is under every face's cap.
    assert!(theme().inactive_cap(text) >= 0.12 && theme().inactive_cap(keyword) >= 0.12);
    let (text, keyword) = (toward_paper(text, 0.12), toward_paper(keyword, 0.12));
    assert_eq!(colours(&[dimmed(&lines, 0.12)]), [text, text, keyword]);
}

#[test]
fn each_face_goes_no_further_than_its_cap() {
    let lines: [&[Span<'_>]; 1] = [&SPANS];
    let theme = theme();
    let caps = [Face::Text, Face::SyntaxKeyword].map(|face| theme.inactive_cap(face));
    assert!(caps.iter().any(|&cap| cap < INACTIVE_DIM_MOST), "{caps:?}");
    let [text, keyword] = [Face::Text, Face::SyntaxKeyword]
        .map(|face| toward_paper(face, INACTIVE_DIM_MOST.min(theme.inactive_cap(face))));
    let drawn = colours(&[dimmed(&lines, INACTIVE_DIM_MOST)]);
    assert_eq!(drawn, [text, text, keyword]);
}

#[test]
fn only_the_pane_not_in_use_is_dimmed() {
    let lines: [&[Span<'_>]; 1] = [&SPANS[..1]];
    let in_use = pane(1, rect(1, 0, 1, 10), 0, PaneContent::Lines(&lines));
    let text = theme().foreground(Face::Text);
    let dim = toward_paper(Face::Text, 0.12);
    let drawn = colours(&[dimmed(&lines, 0.12), in_use]);
    assert_eq!(drawn.iter().filter(|&&c| c == dim).count(), 2, "{drawn:?}");
    assert_eq!(drawn.iter().filter(|&&c| c == text).count(), 2, "{drawn:?}");
}

#[test]
fn a_picture_not_in_use_goes_toward_the_text_s_paper_and_its_marks_ink_toward_theirs() {
    let image = PaneImage {
        id: 7,
        version: 1,
        keep: true,
        width: 40,
        height: 30,
        pixels: vec![255; 40 * 30 * 4].into(),
    };
    let marks = [ImageMark {
        area: [0.0, 0.0, 0.5, 0.5],
        face: Face::SearchMatch,
    }];
    let view = |dim| ImageView {
        image: &image,
        dim,
        placement: Placement::Shown(Shown {
            width: 40,
            height: 30,
            scroll: (0, 0),
            turns: 0,
            flipped: false,
            inset: (0, 0),
        }),
        marks: &marks,
        recolour: None,
    };
    let drawn = |dim, by| {
        let panes = [Pane {
            dim: by,
            ..pane(0, rect(0, 0, 10, 20), 0, PaneContent::Image(view(dim)))
        }];
        let mut scene = Scene::new(LIMITS, theme());
        build(&mut scene, &panes, &mut FakeAtlas::default());
        let images = scene.images();
        (images[0].instance.dim, images[1].instance.ink)
    };
    let [r, g, b, _] = theme().background(Face::Text);
    let (picture, ink) = drawn(false, 0.12);
    assert_eq!(picture, [r, g, b, 0.12]);
    let theme = theme();
    let [ir, ig, ib, _] = theme.foreground(Face::SearchMatch);
    let paper = theme.background(Face::SearchMatch);
    assert_eq!(ink, unfocused_ink([ir, ig, ib, 1.0], paper, 0.12));
    // A picture dimmed already, as under a page's float, goes as far as the two together.
    let (already, _) = drawn(true, 0.0);
    let (both, _) = drawn(true, 0.12);
    let together = 1.0 - (1.0 - already[3]) * (1.0 - 0.12);
    assert!((both[3] - together).abs() < 1e-6, "{both:?}");
}
