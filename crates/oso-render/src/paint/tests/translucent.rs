//! A translucent background's fills in real pixels (ADR 0257, ADR 0260): what stands for the default
//! background in the tiled layer shows exactly the clear, and the rest stays opaque. Every
//! glyph is dimmed toward its paper, a float's and a terminal's too, a colour glyph too.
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

/// One colour glyph per character, an opaque block of `rgba` (sRGB bytes), as an emoji is drawn.
pub(super) struct Colours(pub(super) [u8; 4]);

impl TextSystem for Colours {
    fn metrics(&self) -> CellMetrics {
        Blocks(255).metrics()
    }

    fn shape(&mut self, text: &str, style: FontStyle, out: &mut Vec<ShapedGlyph>) {
        Blocks(255).shape(text, style, out);
    }

    fn rasterize(&mut self, _key: GlyphKey) -> Option<GlyphBitmap> {
        Some(GlyphBitmap {
            width: 10,
            height: 20,
            left: 0,
            top: 16,
            format: GlyphFormat::Color,
            data: self.0.repeat(200),
        })
    }
}

#[test]
#[ignore = "needs a GPU"]
fn every_glyph_dims_toward_its_own_paper_and_none_at_alpha_one() {
    let word = [Span {
        text: "xx",
        face: Face::Text,
    }];
    let lines: [&[Span<'_>]; 1] = [&word];
    // A diff's added text in a float, on the added band, not the frame's background.
    let selected = [Span {
        text: "xx",
        face: Face::DiffAdded,
    }];
    let float_lines: [&[Span<'_>]; 1] = [&selected];
    let cells = [cell('x', GridColor::Default)];
    let rows = [GridRow {
        generation: 1,
        cells: &cells,
        text: "",
        graphemes: &[],
    }];
    let content = |pane: Pane<'static>, content| Pane { content, ..pane };
    // A text pane at y 8..28, a float's text at y 48..68 and a terminal at y 88..108.
    let panes = [
        pane(0, (0, 0, 1, 4), 0, None, &lines),
        pane(
            1,
            (2, 0, 1, 4),
            Layer::FLOAT.0,
            Some(Face::DiffAdded),
            &float_lines,
        ),
        content(pane(2, (4, 0, 1, 4), 0, None, &[]), grid(&rows)),
    ];
    let target = (WIDTH, HEIGHT, wgpu::TextureFormat::Rgba8Unorm);
    let dim = unfocused_dim(0.6);
    let dimmed = crate::theme::unfocused_ink(INK(), PAPER(), dim);
    let (band_ink, band_paper) = (
        theme().foreground(Face::DiffAdded),
        theme().background(Face::DiffAdded),
    );
    let on_band = crate::theme::unfocused_ink(band_ink, band_paper, dim);
    let on_text = crate::theme::unfocused_ink(band_ink, PAPER(), dim);
    assert!(
        (eight_bit(on_band) - eight_bit(on_text)).abs() > 2,
        "the band's paper tells apart from the frame's"
    );
    let pixels = render_at(&panes, &mut Blocks(255), theme(), target, 0.6);
    for (y, want, what) in [
        (18, dimmed, "text"),
        (58, on_band, "a float's text on a band"),
        (98, dimmed, "a terminal's"),
    ] {
        assert_eq!(alpha(&pixels, 12, y), 255, "{what}: opaque");
        assert_is(&pixels, (12, y), want, what);
    }
    let pixels = render_at(&panes, &mut Blocks(255), theme(), target, 1.0);
    for (y, want, what) in [
        (18, INK(), "text"),
        (58, band_ink, "a float's text on a band"),
        (98, INK(), "a terminal's"),
    ] {
        assert_is(&pixels, (12, y), want, what);
    }
}

#[test]
#[ignore = "needs a GPU"]
fn one_painter_dims_and_undims_frame_by_frame_as_presented_frames_and_captures_alternate() {
    let word = [Span {
        text: "xx",
        face: Face::Text,
    }];
    let lines: [&[Span<'_>]; 1] = [&word];
    let panes = [pane(0, (0, 0, 1, 4), 0, None, &lines)];
    let target @ (width, height, format) = (WIDTH, HEIGHT, wgpu::TextureFormat::Rgba8Unorm);
    let (device, _) = gpu();
    let mut painter = Painter::new(device, format, width as f32, height as f32, theme());
    let dimmed = crate::theme::unfocused_ink(INK(), PAPER(), unfocused_dim(0.6));
    let frame = |painter: &mut Painter, alpha| {
        render_with(painter, &panes, &mut Blocks(255), target, alpha)
    };
    // Presented while unfocused, captured, presented again; a theme set between keeps the dim.
    assert_is(&frame(&mut painter, 0.6), (12, 18), dimmed, "presented");
    assert_is(&frame(&mut painter, 1.0), (12, 18), INK(), "captured");
    assert_is(
        &frame(&mut painter, 0.6),
        (12, 18),
        dimmed,
        "presented again",
    );
    painter.set_theme(&gpu().1, theme());
    assert_is(&frame(&mut painter, 0.6), (12, 18), dimmed, "after a theme");
    assert_is(&frame(&mut painter, 1.0), (12, 18), INK(), "focused");
}

#[test]
#[ignore = "needs a GPU"]
fn a_colour_glyph_dims_toward_its_paper() {
    let word = [Span {
        text: "x",
        face: Face::Text,
    }];
    let lines: [&[Span<'_>]; 1] = [&word];
    let panes = [pane(0, (0, 0, 1, 4), 0, None, &lines)];
    let target = (WIDTH, HEIGHT, wgpu::TextureFormat::Rgba8Unorm);
    let emoji = [crate::theme::decode(200.0 / 255.0), 0.0, 0.0, 1.0];
    let mut system = Colours([200, 40, 40, 255]);
    let pixels = render_at(&panes, &mut system, theme(), target, 0.6);
    let dimmed = crate::theme::unfocused_ink(emoji, PAPER(), unfocused_dim(0.6));
    assert_eq!(alpha(&pixels, 12, 18), 255, "opaque");
    assert_is(&pixels, (12, 18), dimmed, "dimmed");
    let pixels = render_at(&panes, &mut system, theme(), target, 1.0);
    assert_is(&pixels, (12, 18), emoji, "as drawn");
}
