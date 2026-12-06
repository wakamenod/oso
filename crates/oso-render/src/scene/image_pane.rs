//! A pane that shows a picture (ADR 0206, B3c; ADR 0231): from the pane's top left, as wide as
//! the pane with its height to scale, or at one of its pixels to one of the screen's, cut at the
//! pane's edges, dimmed half way to the text's background when asked; and a column of small
//! pictures, one a row, as a list's icons.
//!
//! Must not depend on: `text_pane` or `grid_pane`; a picture has no text.

use oso_core::frame::CellRect;

use super::Draws;
use crate::image::{ImageDraw, ImageInstance, MAX_IMAGES};
use crate::pane::{Face, ImageView, PaneImage, Placement};
use crate::text::Layout;

/// How far a dimmed picture goes towards the background.
const DIM: f32 = 0.5;

/// Adds `view`'s picture over `region`, if there is room and it has pixels.
pub(super) fn draw_image(
    draws: &mut Draws,
    view: &ImageView<'_>,
    layout: &Layout,
    region: CellRect,
) {
    let image = view.image;
    if draws.images.len() >= MAX_IMAGES || image.width == 0 || image.height == 0 {
        return;
    }
    let Some(rect) = layout.frame_cells(region) else {
        return;
    };
    let size = (image.width, image.height);
    let placed = match view.placement {
        Placement::Width => placed(rect, size),
        Placement::Pixels => at_pixels(rect, size),
    };
    let Some(instance) = placed else {
        return;
    };
    let dim = if view.dim {
        let [r, g, b, _] = draws.theme.background(Face::Text);
        [r, g, b, DIM]
    } else {
        [0.0; 4]
    };
    draws.images.push(ImageDraw {
        image: image.clone(),
        instance: ImageInstance { dim, ..instance },
    });
}

/// Adds each of `icons`' pictures on its row of `region`, from its top, as large as fits the row
/// and the region's width, to scale, centred there, while there is room for them.
pub(super) fn draw_icons(
    draws: &mut Draws,
    icons: &[Option<PaneImage>],
    layout: &Layout,
    region: CellRect,
) {
    for (row, icon) in icons.iter().enumerate().take(region.rows) {
        let Some(image) = icon else {
            continue;
        };
        if draws.images.len() >= MAX_IMAGES {
            return;
        }
        let cells = CellRect {
            row: region.row + row,
            rows: 1,
            ..region
        };
        let Some(instance) = layout
            .frame_cells(cells)
            .and_then(|rect| fitted(rect, (image.width, image.height)))
        else {
            continue;
        };
        draws.images.push(ImageDraw {
            image: image.clone(),
            instance,
        });
    }
}

/// Where a picture of `size` goes in `rect`: as large as fits, to scale, centred, on whole
/// pixels. None for no pixels.
fn fitted(rect: oso_core::frame::PixelRect, (width, height): (u32, u32)) -> Option<ImageInstance> {
    if width == 0 || height == 0 || rect.width <= 0.0 || rect.height <= 0.0 {
        return None;
    }
    #[expect(
        clippy::cast_precision_loss,
        reason = "a picture's sides fit an f32's mantissa"
    )]
    let (width, height) = (width as f32, height as f32);
    let scale = (rect.width / width).min(rect.height / height);
    let (drawn_width, drawn_height) = ((width * scale).floor(), (height * scale).floor());
    if drawn_width < 1.0 || drawn_height < 1.0 {
        return None;
    }
    let x = (rect.x + (rect.width - drawn_width) / 2.0).round();
    let y = (rect.y + (rect.height - drawn_height) / 2.0).round();
    Some(ImageInstance {
        rect: [x, y, drawn_width, drawn_height],
        uv: [0.0, 0.0, 1.0, 1.0],
        dim: [0.0; 4],
    })
}

/// Where a picture of `size` goes in `rect`: as wide, its height to scale, cut at the bottom.
fn placed(rect: oso_core::frame::PixelRect, (width, height): (u32, u32)) -> Option<ImageInstance> {
    #[expect(
        clippy::cast_precision_loss,
        reason = "a picture's sides fit an f32's mantissa"
    )]
    let (width, height) = (width as f32, height as f32);
    if rect.width <= 0.0 || rect.height <= 0.0 {
        return None;
    }
    let drawn = height * rect.width / width;
    let shown = drawn.min(rect.height);
    Some(ImageInstance {
        rect: [rect.x, rect.y, rect.width, shown],
        uv: [0.0, 0.0, 1.0, shown / drawn],
        dim: [0.0; 4],
    })
}

/// Where a picture of `size` goes in `rect` at one of its pixels to one of the screen's, from
/// the top left, cut at the right and the bottom.
fn at_pixels(
    rect: oso_core::frame::PixelRect,
    (width, height): (u32, u32),
) -> Option<ImageInstance> {
    #[expect(
        clippy::cast_precision_loss,
        reason = "a picture's sides fit an f32's mantissa"
    )]
    let (width, height) = (width as f32, height as f32);
    if rect.width <= 0.0 || rect.height <= 0.0 {
        return None;
    }
    let (shown_width, shown_height) = (width.min(rect.width), height.min(rect.height));
    Some(ImageInstance {
        rect: [rect.x, rect.y, shown_width, shown_height],
        uv: [0.0, 0.0, shown_width / width, shown_height / height],
        dim: [0.0; 4],
    })
}

#[cfg(test)]
mod tests {
    use oso_core::frame::PixelRect;

    use super::{at_pixels, fitted, placed};

    #[test]
    fn a_picture_at_its_pixels_is_cut_at_the_right_and_the_bottom() {
        let rect = PixelRect {
            x: 10.0,
            y: 20.0,
            width: 100.0,
            height: 50.0,
        };
        let small = at_pixels(rect, (40, 30)).unwrap();
        assert_eq!(
            (small.rect, small.uv),
            ([10.0, 20.0, 40.0, 30.0], [0.0, 0.0, 1.0, 1.0])
        );
        let large = at_pixels(rect, (200, 100)).unwrap();
        assert_eq!(
            (large.rect, large.uv),
            ([10.0, 20.0, 100.0, 50.0], [0.0, 0.0, 0.5, 0.5])
        );
    }

    #[test]
    fn an_icon_is_as_large_as_fits_to_scale_and_centred() {
        let rect = PixelRect {
            x: 10.0,
            y: 20.0,
            width: 16.0,
            height: 20.0,
        };
        // Square: as wide as the cells, centred down the row.
        let square = fitted(rect, (32, 32)).unwrap();
        assert_eq!(
            (square.rect, square.uv),
            ([10.0, 22.0, 16.0, 16.0], [0.0, 0.0, 1.0, 1.0])
        );
        // Twice as wide as tall: as wide as the cells, half as tall.
        let wide = fitted(rect, (64, 32)).unwrap();
        assert_eq!(wide.rect, [10.0, 26.0, 16.0, 8.0]);
        // Tall: as tall as the row, centred across.
        let tall = fitted(rect, (10, 40)).unwrap();
        assert_eq!(tall.rect, [16.0, 20.0, 5.0, 20.0]);
        // No pixels, or no room: nothing.
        assert!(fitted(rect, (0, 32)).is_none());
        let none = PixelRect { width: 0.0, ..rect };
        assert!(fitted(none, (32, 32)).is_none());
    }

    #[test]
    fn a_picture_fills_the_width_and_is_cut_at_the_bottom() {
        let rect = PixelRect {
            x: 10.0,
            y: 20.0,
            width: 400.0,
            height: 300.0,
        };
        let same = placed(rect, (400, 300)).unwrap();
        assert_eq!(
            (same.rect, same.uv),
            ([10.0, 20.0, 400.0, 300.0], [0.0, 0.0, 1.0, 1.0])
        );
        // Twice as large: drawn at half its size, whole.
        let large = placed(rect, (800, 600)).unwrap();
        assert_eq!(large.rect, [10.0, 20.0, 400.0, 300.0]);
        // Taller than the pane: cut at the bottom.
        let tall = placed(rect, (400, 600)).unwrap();
        assert_eq!((tall.rect[3], tall.uv[3]), (300.0, 0.5));
        // Shorter: the rest of the pane shows its background.
        let short = placed(rect, (400, 150)).unwrap();
        assert_eq!((short.rect[3], short.uv[3]), (150.0, 1.0));
    }
}
