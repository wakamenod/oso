//! A window not in use in real pixels (ADR 0298): its glyphs go toward their paper, a colour
//! glyph's too, and an unfocused frame's dim (ADR 0260) adds to theirs.
//!
//! Must not depend on: a font backend; the glyphs are solid blocks.

use super::translucent::Colours;
use super::*;
use crate::theme::unfocused_ink;

/// How far the pane is dimmed: the default, under the text's cap in every theme.
const DIM: f32 = 0.12;

/// The two dims together, as the shader mixes them.
fn together(dim: f32, unfocused: f32) -> f32 {
    1.0 - (1.0 - dim) * (1.0 - unfocused)
}

#[test]
#[ignore = "needs a GPU"]
fn a_glyph_not_in_use_goes_toward_its_paper_and_an_unfocused_frame_s_dim_adds_to_it() {
    let word = [Span {
        text: "x",
        face: Face::Text,
    }];
    let lines: [&[Span<'_>]; 1] = [&word];
    let panes = [Pane {
        dim: DIM,
        ..pane(0, (0, 0, 1, 4), 0, None, &lines)
    }];
    let target = (WIDTH, HEIGHT, wgpu::TextureFormat::Rgba8Unorm);
    let pixels = render_at(&panes, &mut Blocks(255), theme(), target, 1.0);
    let dimmed = unfocused_ink(INK(), PAPER(), DIM);
    assert_is(&pixels, (12, 18), dimmed, "not in use");
    let pixels = render_at(&panes, &mut Blocks(255), theme(), target, 0.6);
    let both = unfocused_ink(INK(), PAPER(), together(DIM, unfocused_dim(0.6)));
    assert_is(&pixels, (12, 18), both, "not in use and unfocused");
}

#[test]
#[ignore = "needs a GPU"]
fn a_colour_glyph_not_in_use_goes_toward_its_paper_and_an_unfocused_frame_s_dim_adds_to_it() {
    let word = [Span {
        text: "x",
        face: Face::Text,
    }];
    let lines: [&[Span<'_>]; 1] = [&word];
    let panes = [Pane {
        dim: DIM,
        ..pane(0, (0, 0, 1, 4), 0, None, &lines)
    }];
    let target = (WIDTH, HEIGHT, wgpu::TextureFormat::Rgba8Unorm);
    let emoji = [crate::theme::decode(200.0 / 255.0), 0.0, 0.0, 1.0];
    let mut system = Colours([200, 40, 40, 255]);
    let pixels = render_at(&panes, &mut system, theme(), target, 1.0);
    assert_eq!(alpha(&pixels, 12, 18), 255, "opaque");
    assert_is(
        &pixels,
        (12, 18),
        unfocused_ink(emoji, PAPER(), DIM),
        "not in use",
    );
    let pixels = render_at(&panes, &mut system, theme(), target, 0.6);
    let both = unfocused_ink(emoji, PAPER(), together(DIM, unfocused_dim(0.6)));
    assert_is(&pixels, (12, 18), both, "not in use and unfocused");
}
