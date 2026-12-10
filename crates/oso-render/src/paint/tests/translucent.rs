//! A translucent background's fills in real pixels (ADR 0257): what stands for the default
//! background in the tiled layer shows exactly the clear, and the rest stays opaque.
//!
//! Must not depend on: a font backend; the glyphs are solid blocks that reach past their rows.

use super::*;
use crate::pane::{GridCell, GridColor, GridRow, GridStyle, GridView};

fn cell(ch: char, bg: GridColor) -> GridCell {
    GridCell {
        ch,
        fg: GridColor::Default,
        bg,
        underline_color: GridColor::Default,
        style: GridStyle::default(),
    }
}

fn grid<'a>(rows: &'a [GridRow<'a>]) -> PaneContent<'a> {
    PaneContent::Grid(GridView {
        id: 7,
        rows,
        cursor: None,
        preedit: None,
        preedit_at: (0, 0),
    })
}

/// Whether the pixel at `(x, y)` is the clear at alpha 0.6: the background premultiplied, its
/// alpha 153, and no darker for a fill blended over it.
fn assert_clear(pixels: &[u8], (x, y): (u32, u32), what: &str) {
    let a = i32::from(alpha(pixels, x, y));
    assert!((a - 153).abs() <= 1, "{what} at ({x}, {y}): alpha {a}");
    let paper = PAPER();
    assert_is(pixels, (x, y), [paper[0] * 0.6, 0.0, 0.0, 1.0], what);
}

#[test]
#[ignore = "needs a GPU"]
fn a_tiled_terminal_and_a_divider_show_the_clear_and_the_rest_stays_opaque() {
    // Row 0 of the terminal: a blank cell of the default background, a blank of its own colour,
    // and a glyph. Its second row has no cells.
    let cells = [
        cell(' ', GridColor::Default),
        cell(' ', GridColor::Rgb([0, 0, 255])),
        cell(' ', GridColor::Default),
        cell('x', GridColor::Default),
    ];
    let rows = [GridRow {
        generation: 1,
        cells: &cells,
        text: "",
        graphemes: &[],
    }];
    let float_rows = [GridRow {
        generation: 1,
        cells: &cells[..1],
        text: "",
        graphemes: &[],
    }];
    let content = |pane: Pane<'static>, content| Pane { content, ..pane };
    // Cells are 10 x 20 px from 8 px: the terminal is x 8..48, y 8..48, the divider x 48..58,
    // the float's body y 88..108 and the float's terminal y 108..128.
    let panes = [
        content(pane(0, (0, 0, 2, 4), 0, None, &[]), grid(&rows)),
        content(
            pane(1, (0, 4, 4, 1), 0, Some(Face::Text), &[]),
            PaneContent::Divider,
        ),
        pane(2, (4, 0, 1, 4), Layer::FLOAT.0, Some(Face::Text), &[]),
        content(
            pane(3, (5, 0, 1, 4), Layer::FLOAT.0, None, &[]),
            grid(&float_rows),
        ),
    ];
    let target = (WIDTH, HEIGHT, wgpu::TextureFormat::Rgba8Unorm);
    let pixels = render_at(&panes, &mut Blocks(255), theme(), target, 0.6);
    assert_clear(&pixels, (13, 18), "a default-background cell");
    assert_clear(&pixels, (13, 42), "the terminal past its rows");
    assert_clear(&pixels, (50, 60), "the divider's column");
    assert_eq!(alpha(&pixels, 23, 18), 255, "a cell of its own colour");
    assert_eq!(alpha(&pixels, 43, 18), 255, "a glyph's core");
    assert_eq!(alpha(&pixels, 20, 98), 255, "a float's body");
    assert_eq!(alpha(&pixels, 20, 118), 255, "a float's terminal");
    assert_is(&pixels, (20, 98), PAPER(), "a float's body");

    // Captured, as at alpha 1, every pixel is opaque.
    let pixels = render_at(&panes, &mut Blocks(255), theme(), target, 1.0);
    assert!(pixels.chunks_exact(4).all(|pixel| pixel[3] == 255));
}
