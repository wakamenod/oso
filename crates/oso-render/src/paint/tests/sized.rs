//! A peek drawn at a size of its own (ADR 0263), in real pixels: its projection is its
//! texture's, and after it the window's frame is drawn as before, at the surface's size and
//! with nothing shaped again.
//!
//! Must not depend on: a font backend; the glyphs are solid blocks.

use super::*;

/// The peek's texture, smaller than the surface's 128 x 128 and not square.
const PEEK: (u32, u32) = (64, 48);

/// A pane filled in `Face::Boxed` over row 0, columns 0 to 3: x 8..48 and y 8..28.
fn boxed<'a>(id: u32, lines: &'a [&'a [Span<'a>]]) -> Pane<'a> {
    pane(id, (0, 0, 1, 4), 0, Some(Face::Boxed), lines)
}

/// The red of the pixel at `(x, y)` of an image `width` wide.
fn red_in(pixels: &[u8], width: u32, (x, y): (u32, u32)) -> i32 {
    i32::from(pixels[((y * width + x) * 4) as usize])
}

#[test]
#[ignore = "needs a GPU"]
fn a_peek_is_drawn_at_its_own_size_and_the_window_after_it_as_before() {
    let target = (WIDTH, HEIGHT, wgpu::TextureFormat::Rgba8Unorm);
    let (device, queue) = gpu();
    let mut painter = Painter::new(device, target.2, WIDTH as f32, HEIGHT as f32, theme());
    let mut system = Blocks(255);
    let shown = [Span {
        text: "xx",
        face: Face::Text,
    }];
    let shown: [&[Span<'_>]; 1] = [&shown];
    let window = [pane(0, (1, 1, 1, 4), 0, None, &shown)];
    let before = render_with(&mut painter, &window, &mut system, target, 1.0);
    let shaped = painter.scene.shaped_count();
    assert!(shaped > 0);

    // The peek's pane has the window's id and other text: its rows are kept apart all the same.
    let peeked = [Span {
        text: "yyy",
        face: Face::Text,
    }];
    let peeked: [&[Span<'_>]; 1] = [&peeked];
    let peek = [boxed(0, &peeked)];
    let (width, height) = PEEK;
    let pixels = painter.sized(queue, PEEK, (WIDTH, HEIGHT), |painter| {
        render_with(painter, &peek, &mut system, (width, height, target.2), 1.0)
    });
    assert_eq!(pixels.len(), (width * height * 4) as usize);
    let (fill, paper) = (
        eight_bit(theme().background(Face::Boxed)),
        eight_bit(PAPER()),
    );
    let at = |x, y| red_in(&pixels, width, (x, y));
    // Past the glyphs, which reach 30 px from x 8: the fill at the size it was laid out at.
    for (x, y, want, what) in [
        (40, 18, fill, "inside the pane"),
        (47, 27, fill, "the pane's last pixel"),
        (48, 18, paper, "past its right edge"),
        (40, 28, paper, "below it"),
        (60, 44, paper, "the texture's far corner"),
    ] {
        assert!(
            (at(x, y) - want).abs() <= 1,
            "{what} at ({x}, {y}): {}",
            at(x, y)
        );
    }
    assert_eq!(
        painter.scene.shaped_count(),
        shaped,
        "the window's rows are back"
    );

    let after = render_with(&mut painter, &window, &mut system, target, 1.0);
    assert_eq!(
        painter.scene.shaped_count(),
        shaped,
        "the window shaped nothing again"
    );
    assert!(
        after == before,
        "the window's frame is drawn as before the peek"
    );
}
