//! A float half there in real pixels (ADR 0299): its panel, a glyph, a colour glyph and a
//! picture are each half of themselves over what is under them, and the panel's shadow does not
//! darken what shows through it.
//!
//! Must not depend on: a font backend; the glyphs are solid blocks.

use super::translucent::Colours;
use super::*;
use crate::pane::PaneImage;

const HALF: Lift = Lift {
    opacity: 0.5,
    down: 0.0,
};

/// `over` at half over `under`, blended in linear light, as the target is.
fn half(over: [f32; 4], under: [f32; 4]) -> [f32; 4] {
    [0, 1, 2, 3].map(|i| f32::midpoint(over[i], under[i]))
}

#[test]
#[ignore = "needs a GPU"]
fn a_panel_half_there_is_half_its_fill_and_half_what_is_under_it() {
    let cells = CellRect {
        row: 1,
        column: 2,
        rows: 3,
        columns: 7,
    };
    let panel = Pane {
        panel: Some(Panel {
            cells,
            inside: crate::pane::Inside::NONE,
            field: None,
            field_room: cells,
            keys: &[],
            selected: None,
            marked: None,
            fill: FloatFill::Prompt,
            edge: Face::FloatEdge,
            chips: &[],
        }),
        lift: HALF,
        ..pane(1, (0, 0, 6, 11), 16, None, &[])
    };
    let pixels = draw(&[panel]);
    let fill = theme().float_fill(FloatFill::Prompt);
    assert_is(&pixels, (60, 55), half(fill, PAPER()), "the panel's middle");
}

#[test]
#[ignore = "needs a GPU"]
fn a_glyph_and_a_colour_glyph_half_there_are_half_of_themselves() {
    let word = [Span {
        text: "x",
        face: Face::Text,
    }];
    let lines: [&[Span<'_>]; 1] = [&word];
    let panes = [Pane {
        lift: HALF,
        ..pane(0, (0, 0, 1, 4), 0, None, &lines)
    }];
    assert_is(&draw(&panes), (12, 18), half(INK(), PAPER()), "a glyph");
    let target = (WIDTH, HEIGHT, wgpu::TextureFormat::Rgba8Unorm);
    let mut system = Colours([200, 40, 40, 255]);
    let pixels = render(&panes, &mut system, theme(), target);
    let [r, g, b] = [200.0f32, 40.0, 40.0].map(|v| crate::theme::decode(v / 255.0));
    assert_is(
        &pixels,
        (12, 18),
        half([r, g, b, 1.0], PAPER()),
        "a colour glyph",
    );
}

#[test]
#[ignore = "needs a GPU"]
fn a_picture_half_there_is_half_of_itself() {
    let white = PaneImage {
        id: 1,
        version: 1,
        keep: false,
        width: 2,
        height: 2,
        pixels: vec![255u8; 16].into(),
    };
    let icons = [Some(white)];
    let panes = [Pane {
        content: PaneContent::Icons(&icons),
        lift: HALF,
        ..pane(0, (1, 1, 1, 2), 17, None, &[])
    }];
    assert_is(
        &draw(&panes),
        (28, 38),
        half([1.0; 4], PAPER()),
        "a picture",
    );
}
