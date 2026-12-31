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
    light: None,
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

/// The light is where it should be on each side of the edge, and nowhere before it starts its way or
/// once it is round.
#[test]
#[ignore = "needs a GPU"]
fn a_light_goes_once_round_a_panels_edge() {
    let cells = CellRect {
        row: 1,
        column: 1,
        rows: 4,
        columns: 9,
    };
    let lit = |light: Option<f32>| {
        let panel = Pane {
            panel: Some(Panel {
                cells,
                inside: crate::pane::Inside::NONE,
                field: None,
                field_room: cells,
                keys: &[],
                selected: None,
                marked: None,
                fill: FloatFill::Surface,
                edge: Face::PaneEdgeFocused,
                chips: &[],
            }),
            lift: Lift {
                light,
                ..Lift::NONE
            },
            ..pane(1, (0, 0, 6, 11), 16, None, &[])
        };
        draw(&[panel])
    };
    let still = lit(None);
    // The pixels that the light changed, by the half of the picture they are in.
    let changed = |along: f32| {
        let pixels = lit(Some(along));
        let mut halves = [0; 4];
        let each = still.chunks_exact(4).zip(pixels.chunks_exact(4));
        for (at, _) in each.enumerate().filter(|(_, (a, b))| a != b) {
            let (x, y) = (at % WIDTH as usize, at / WIDTH as usize);
            halves[usize::from(y >= HEIGHT as usize / 2)] += 1;
            halves[2 + usize::from(x >= WIDTH as usize / 2)] += 1;
        }
        halves
    };
    assert_eq!(changed(1.0), [0; 4], "it is gone");
    let [top, bottom, left, right] = changed(0.2);
    assert!(
        top > 0 && bottom == 0,
        "along the top first: {top} {bottom}"
    );
    assert!(left > 0 && right > 0, "{left} {right}");
    let [top, bottom, ..] = changed(0.6);
    assert!(bottom > top, "then the bottom: {top} {bottom}");
    // On the top edge, the front is in the text's colour and the tail in the theme's cyan: more red
    // than the edge in the accent, and less.
    let pixels = lit(Some(0.15));
    let differs = |x: u32, y: u32| red(&still, x, y) != red(&pixels, x, y);
    let outside = (0..HEIGHT).find(|&y| (0..WIDTH).any(|x| differs(x, y)));
    // The light is a pixel wider than the edge, which is under it from the next row on.
    let row = outside.expect("a light") + 1;
    let front = (0..WIDTH).rfind(|&x| differs(x, row)).expect("its front") - 1;
    let tail = front - 24;
    assert!(
        red(&pixels, front, row) > red(&still, front, row),
        "the front"
    );
    assert!(red(&pixels, tail, row) < red(&still, tail, row), "the tail");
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
