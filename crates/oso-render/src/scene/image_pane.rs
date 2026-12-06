//! A pane that shows a picture (ADR 0206, B3c; ADR 0231): from the pane's top left, as wide as
//! the pane with its height to scale, or turned, flipped, sized and scrolled as image-mode shows
//! it, cut at the pane's edges, dimmed half way to the text's background when asked; and a
//! column of small pictures, one a row, as a list's icons.
//!
//! Must not depend on: `text_pane` or `grid_pane`; a picture has no text.

use oso_core::frame::CellRect;

use super::Draws;
use crate::image::{ImageDraw, ImageInstance, MAX_IMAGES};
use crate::pane::{Face, ImageView, PaneImage, Placement, Shown};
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
        Placement::Shown(shown) => shown_in(rect, shown),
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
        uv: ImageInstance::upright([0.0, 0.0, 1.0, 1.0]),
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
        uv: ImageInstance::upright([0.0, 0.0, 1.0, shown / drawn]),
        dim: [0.0; 4],
    })
}

/// Where a picture goes in `rect` as `shown` says: the part of it in view from its scroll,
/// from the top left moved by its inset, and which point of the picture each corner of that
/// part shows. None when none of it is in view.
fn shown_in(rect: oso_core::frame::PixelRect, shown: Shown) -> Option<ImageInstance> {
    #[expect(
        clippy::cast_precision_loss,
        reason = "a picture's sides and scroll fit an f32's mantissa"
    )]
    let (width, height, scroll_x, scroll_y) = (
        shown.width as f32,
        shown.height as f32,
        shown.scroll.0 as f32,
        shown.scroll.1 as f32,
    );
    #[expect(
        clippy::cast_precision_loss,
        reason = "an inset within a pane fits an f32's mantissa"
    )]
    let (inset_x, inset_y) = (shown.inset.0 as f32, shown.inset.1 as f32);
    let (room_x, room_y) = (rect.width - inset_x, rect.height - inset_y);
    if width <= 0.0 || height <= 0.0 || room_x <= 0.0 || room_y <= 0.0 {
        return None;
    }
    let (right, bottom) = (
        (scroll_x + room_x).min(width),
        (scroll_y + room_y).min(height),
    );
    if right <= scroll_x || bottom <= scroll_y {
        return None;
    }
    let (x0, y0, x1, y1) = (
        scroll_x / width,
        scroll_y / height,
        right / width,
        bottom / height,
    );
    let corner = |x: f32, y: f32| picture_point(x, y, shown.turns, shown.flipped);
    let [top_left, top_right, bottom_left, bottom_right] = [
        corner(x0, y0),
        corner(x1, y0),
        corner(x0, y1),
        corner(x1, y1),
    ];
    Some(ImageInstance {
        rect: [
            rect.x + inset_x,
            rect.y + inset_y,
            right - scroll_x,
            bottom - scroll_y,
        ],
        uv: [
            top_left.0,
            top_left.1,
            top_right.0,
            top_right.1,
            bottom_left.0,
            bottom_left.1,
            bottom_right.0,
            bottom_right.1,
        ],
        dim: [0.0; 4],
    })
}

/// The point of a picture, from 0 to 1 each way, that shows at `x`, `y` of it as shown, from 0
/// to 1 each way, once it is turned `turns` quarters clockwise and then flipped.
fn picture_point(x: f32, y: f32, turns: u8, flipped: bool) -> (f32, f32) {
    let mut point = (if flipped { 1.0 - x } else { x }, y);
    // A quarter turn clockwise puts the picture's (u, v) at (1 - v, u); each one is undone.
    for _ in 0..turns % 4 {
        point = (point.1, 1.0 - point.0);
    }
    point
}

#[cfg(test)]
mod tests {
    use oso_core::frame::PixelRect;

    use super::{fitted, picture_point, placed, shown_in};
    use crate::image::ImageInstance;
    use crate::pane::Shown;

    fn shown(width: u32, height: u32, scroll: (u32, u32), turns: u8, flipped: bool) -> Shown {
        Shown {
            width,
            height,
            scroll,
            turns,
            flipped,
            inset: (0, 0),
        }
    }

    const RECT: PixelRect = PixelRect {
        x: 10.0,
        y: 20.0,
        width: 100.0,
        height: 50.0,
    };

    #[test]
    fn an_inset_moves_the_picture_and_cuts_it_at_the_pane_s_edges() {
        let inset = Shown {
            inset: (30, 5),
            ..shown(40, 30, (0, 0), 0, false)
        };
        let drawn = shown_in(RECT, inset).unwrap();
        assert_eq!(drawn.rect, [40.0, 25.0, 40.0, 30.0]);
        let cut = Shown {
            inset: (80, 30),
            ..shown(40, 30, (0, 0), 0, false)
        };
        let drawn = shown_in(RECT, cut).unwrap();
        assert_eq!(
            drawn.rect,
            [90.0, 50.0, 20.0, 20.0],
            "cut at the right and the bottom"
        );
        let past = Shown {
            inset: (100, 0),
            ..shown(40, 30, (0, 0), 0, false)
        };
        assert!(shown_in(RECT, past).is_none(), "past the pane's right edge");
    }

    #[test]
    fn a_picture_shown_upright_is_cut_at_the_pane_s_edges() {
        let small = shown_in(RECT, shown(40, 30, (0, 0), 0, false)).unwrap();
        assert_eq!(
            (small.rect, small.uv),
            (
                [10.0, 20.0, 40.0, 30.0],
                ImageInstance::upright([0.0, 0.0, 1.0, 1.0])
            )
        );
        let large = shown_in(RECT, shown(200, 100, (0, 0), 0, false)).unwrap();
        assert_eq!(
            (large.rect, large.uv),
            (
                [10.0, 20.0, 100.0, 50.0],
                ImageInstance::upright([0.0, 0.0, 0.5, 0.5])
            )
        );
    }

    #[test]
    fn a_scrolled_picture_shows_from_its_scroll_to_its_end() {
        let scrolled = shown_in(RECT, shown(200, 100, (150, 25), 0, false)).unwrap();
        assert_eq!(
            (scrolled.rect, scrolled.uv),
            (
                [10.0, 20.0, 50.0, 50.0],
                ImageInstance::upright([0.75, 0.25, 1.0, 0.75])
            )
        );
        assert!(shown_in(RECT, shown(200, 100, (200, 0), 0, false)).is_none());
    }

    #[test]
    fn each_corner_shows_the_point_a_turn_and_a_flip_bring_there() {
        // Upright, the top left shows the picture's top left.
        assert_eq!(picture_point(0.0, 0.0, 0, false), (0.0, 0.0));
        // A quarter turn clockwise brings its bottom left to the top left, and its top left to
        // the top right.
        assert_eq!(picture_point(0.0, 0.0, 1, false), (0.0, 1.0));
        assert_eq!(picture_point(1.0, 0.0, 1, false), (0.0, 0.0));
        // Half a turn: its bottom right; three quarters: its top right.
        assert_eq!(picture_point(0.0, 0.0, 2, false), (1.0, 1.0));
        assert_eq!(picture_point(0.0, 0.0, 3, false), (1.0, 0.0));
        assert_eq!(
            picture_point(0.0, 0.0, 5, false),
            (0.0, 1.0),
            "turns go round"
        );
        // Flipped: its top right; turned and then flipped: its top left at the top right, as
        // the flip comes after the turn.
        assert_eq!(picture_point(0.0, 0.0, 0, true), (1.0, 0.0));
        assert_eq!(picture_point(1.0, 0.0, 1, true), (0.0, 1.0));
        assert_eq!(picture_point(0.0, 0.0, 1, true), (0.0, 0.0));
        let turned = shown_in(RECT, shown(30, 40, (0, 0), 1, false)).unwrap();
        assert_eq!(
            turned.uv,
            [0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.0],
            "the picture's left side runs along the top"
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
            (
                [10.0, 22.0, 16.0, 16.0],
                ImageInstance::upright([0.0, 0.0, 1.0, 1.0])
            )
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
            (
                [10.0, 20.0, 400.0, 300.0],
                ImageInstance::upright([0.0, 0.0, 1.0, 1.0])
            )
        );
        // Twice as large: drawn at half its size, whole.
        let large = placed(rect, (800, 600)).unwrap();
        assert_eq!(large.rect, [10.0, 20.0, 400.0, 300.0]);
        // Taller than the pane: cut at the bottom.
        let tall = placed(rect, (400, 600)).unwrap();
        assert_eq!((tall.rect[3], tall.uv[5]), (300.0, 0.5));
        // Shorter: the rest of the pane shows its background.
        let short = placed(rect, (400, 150)).unwrap();
        assert_eq!((short.rect[3], short.uv[5]), (150.0, 1.0));
    }
}
