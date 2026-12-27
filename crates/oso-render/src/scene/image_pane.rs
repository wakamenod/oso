//! A pane that shows a picture (ADR 0206, B3c; ADR 0231): from the pane's top left, as wide as
//! the pane with its height to scale, or turned, flipped, sized and scrolled as image-mode shows
//! it, cut at the pane's edges, coloured again as a PDF's midnight or themed mode says (ADR
//! 0231, step 5e-2), dimmed half way to the text's background when asked, with its marks over
//! it, such as a PDF search's matches (ADR 0231, step 6b); a column of small pictures, one a
//! row, as a list's icons; and a text view's pictures over its blocks' rows (step 8).
//!
//! Must not depend on: `text_pane` or `grid_pane`; a picture has no text.

use oso_core::frame::{CellRect, PixelRect};

use super::tiles::{draw_tile, in_tile};
use super::{Draws, recolour};
use crate::image::{ImageDraw, ImageInstance, MAX_IMAGES, MAX_MARKS};
use crate::live::LiveImage;
use crate::pane::{Face, ImageMark, ImageView, PaneImage, Picture, Placement, Shown, TextView};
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
    if pictures(draws) >= MAX_IMAGES || image.width == 0 || image.height == 0 {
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
    let (fore, back) = recolour::colours(view.recolour, &draws.theme);
    draws.images.push(ImageDraw {
        image: Picture::Still(image.clone()),
        instance: ImageInstance {
            dim,
            fore,
            back,
            ..instance
        },
    });
    if let Placement::Shown(shown) = view.placement {
        draw_marks(draws, image, view.marks, (rect, shown));
    }
}

/// Adds `image`, a frame of a picture that moves, over `region` as `shown` says, if there is
/// room.
pub(super) fn draw_live(
    draws: &mut Draws,
    image: &LiveImage,
    shown: Shown,
    (layout, region): (&Layout, CellRect),
) {
    if pictures(draws) >= MAX_IMAGES {
        return;
    }
    let rect = layout.frame_cells(region);
    if let Some(instance) = rect.and_then(|rect| shown_in(rect, shown)) {
        draws.images.push(ImageDraw {
            image: Picture::Live(image.clone()),
            instance,
        });
    }
}

/// The pictures of the frame so far, its marks left out.
fn pictures(draws: &Draws) -> usize {
    (draws.images.iter())
        .filter(|draw| draw.instance.ink[3] == 0.0)
        .count()
}

/// Adds each of `marks` over `image` as `shown` shows it in `rect`, in its face's colours, the
/// part of it in view, while there is room for them.
fn draw_marks(
    draws: &mut Draws,
    image: &PaneImage,
    marks: &[ImageMark],
    (rect, shown): (PixelRect, Shown),
) {
    let mut room = MAX_MARKS.saturating_sub(draws.images.len() - pictures(draws));
    for mark in marks {
        if room == 0 {
            return;
        }
        let Some(instance) = part_in(rect, shown, shown_area(mark.area, shown)) else {
            continue;
        };
        let paper = draws.theme.background(mark.face);
        let [r, g, b, _] = draws.theme.foreground(mark.face);
        draws.images.push(ImageDraw {
            image: Picture::Still(image.clone()),
            instance: ImageInstance {
                dim: paper,
                ink: [r, g, b, 1.0],
                ..instance
            },
        });
        room -= 1;
    }
}

/// Where `area` of a picture, as fractions of it as its pixels are, shows once it is turned and
/// flipped as `shown` says: its left, top, right and bottom as fractions of it as shown.
fn shown_area([left, top, right, bottom]: [f32; 4], shown: Shown) -> [f32; 4] {
    let (x0, y0) = shown_point(left, top, shown.turns, shown.flipped);
    let (x1, y1) = shown_point(right, bottom, shown.turns, shown.flipped);
    [x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)]
}

/// Where the point `u`, `v` of a picture shows, from 0 to 1 each way, once it is turned `turns`
/// quarters clockwise and then flipped: [`picture_point`] undone.
fn shown_point(u: f32, v: f32, turns: u8, flipped: bool) -> (f32, f32) {
    let mut point = (u, v);
    // A quarter turn clockwise takes (u, v) to (1 - v, u).
    for _ in 0..turns % 4 {
        point = (1.0 - point.1, point.0);
    }
    if flipped {
        point.0 = 1.0 - point.0;
    }
    point
}

/// Adds each of `view`'s pictures over its blocks' rows (ADR 0231, step 8) where `layout`
/// places its row of its screen, as its top and height say (ADR 0246), from its column, cut at
/// the pane's edges and to its row, while there is room for them. A row the view's top cuts,
/// the first's by a `vscroll`, cuts that much of the picture's top too. A picture of a grid is
/// centred in its tile (ADR 0325).
pub(super) fn draw_row_pictures(draws: &mut Draws, view: &TextView<'_>, layout: &Layout) {
    let cell = layout.cell_width();
    for picture in view.pictures {
        if pictures(draws) >= MAX_IMAGES {
            return;
        }
        let row = picture.row..picture.row.saturating_add(1);
        let Some(room) = layout.rows_px(view.screen, row) else {
            continue;
        };
        #[expect(
            clippy::cast_precision_loss,
            reason = "a column within a pane fits an f32's mantissa"
        )]
        let indent = picture.column as f32 * cell;
        if indent >= room.width {
            continue;
        }
        let rect = PixelRect {
            x: room.x + indent,
            width: room.width - indent,
            ..room
        };
        let above = match picture.row {
            0 => view.screen.vscroll(),
            _ => 0,
        };
        let shown = Shown {
            width: picture.width,
            height: picture.height,
            scroll: (0, above),
            turns: picture.turns,
            flipped: picture.flipped,
            inset: (0, 0),
        };
        let shown = match picture.tile {
            Some(tile) => {
                draw_tile(draws, tile, (rect, room, above), layout.metrics().point());
                in_tile(shown, tile)
            }
            None => shown,
        };
        if let Some(mut instance) = shown_in(rect, shown) {
            instance.back[3] = faded_over(draws.theme.background(Face::Text), picture.faded);
            draws.images.push(ImageDraw {
                image: Picture::Still(picture.image.clone()),
                instance,
            });
        }
    }
}

/// How far a picture over `background`, linear, is faded in linear light to look `faded` of the
/// way gone, as it would if it were blended in sRGB: exact for white over a dark background and
/// for black over a light one, which show the most.
fn faded_over([red, green, blue, _]: [f32; 4], faded: f32) -> f32 {
    let faded = faded.clamp(0.0, 1.0);
    if faded == 0.0 {
        return 0.0;
    }
    let below = 0.2126 * red + 0.7152 * green + 0.0722 * blue;
    let seen = below.powf(1.0 / 2.2);
    let over: f32 = if seen < 0.5 { 1.0 } else { 0.0 };
    let mixed = (over + (seen - over) * faded).powf(2.2);
    ((over - mixed) / (over - below)).clamp(0.0, 1.0)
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
        if pictures(draws) >= MAX_IMAGES {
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
            image: Picture::Still(image.clone()),
            instance,
        });
    }
}

/// Where a picture of `size` goes in `rect`: as large as fits, to scale, centred, on whole
/// pixels. None for no pixels.
fn fitted(rect: PixelRect, (width, height): (u32, u32)) -> Option<ImageInstance> {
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
        ink: [0.0; 4],
        fore: [0.0; 4],
        back: [0.0; 4],
        radius: 0.0,
    })
}

/// Where a picture of `size` goes in `rect`: as wide, its height to scale, cut at the bottom.
fn placed(rect: PixelRect, (width, height): (u32, u32)) -> Option<ImageInstance> {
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
        ink: [0.0; 4],
        fore: [0.0; 4],
        back: [0.0; 4],
        radius: 0.0,
    })
}

/// Where a picture goes in `rect` as `shown` says: the part of it in view from its scroll,
/// from the top left moved by its inset, and which point of the picture each corner of that
/// part shows. None when none of it is in view.
fn shown_in(rect: PixelRect, shown: Shown) -> Option<ImageInstance> {
    part_in(rect, shown, [0.0, 0.0, 1.0, 1.0])
}

/// As [`shown_in`], for the `part` of the picture as shown, its left, top, right and bottom as
/// fractions of it: where what is in view of that part goes, and which points it shows.
fn part_in(
    rect: PixelRect,
    shown: Shown,
    [left, top, right, bottom]: [f32; 4],
) -> Option<ImageInstance> {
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
    // The part's pixels, as shown, that are in view.
    let (start_x, start_y) = (
        (left.clamp(0.0, 1.0) * width).max(scroll_x),
        (top.clamp(0.0, 1.0) * height).max(scroll_y),
    );
    let (right, bottom) = (
        (scroll_x + room_x)
            .min(width)
            .min(right.clamp(0.0, 1.0) * width),
        (scroll_y + room_y)
            .min(height)
            .min(bottom.clamp(0.0, 1.0) * height),
    );
    if right <= start_x || bottom <= start_y {
        return None;
    }
    let (x0, y0, x1, y1) = (
        start_x / width,
        start_y / height,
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
            rect.x + inset_x + (start_x - scroll_x),
            rect.y + inset_y + (start_y - scroll_y),
            right - start_x,
            bottom - start_y,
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
        ink: [0.0; 4],
        fore: [0.0; 4],
        back: [0.0; 4],
        radius: 0.0,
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

    use super::{fitted, part_in, picture_point, placed, shown_area, shown_in, shown_point};
    use crate::image::{ImageInstance, MAX_MARKS};
    use crate::pane::{
        Face, ImageMark, ImageView, PaneContent, PaneImage, Picture, Placement, RowPicture, Shown,
    };
    use crate::scene::Scene;
    use crate::scene::tests::{FakeAtlas, LIMITS, build, pane, rect, theme};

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

    #[test]
    fn where_a_point_shows_undoes_which_point_shows_there() {
        for turns in 0..4 {
            for flipped in [false, true] {
                for (x, y) in [(0.0, 0.0), (0.25, 0.75), (1.0, 0.5)] {
                    let (u, v) = picture_point(x, y, turns, flipped);
                    let back = shown_point(u, v, turns, flipped);
                    assert!(
                        (back.0 - x).abs() < 1e-6 && (back.1 - y).abs() < 1e-6,
                        "{turns} {flipped}: {back:?}"
                    );
                }
            }
        }
        // A quarter turn clockwise: the picture's top right shows at the bottom right.
        assert_eq!(
            shown_area([0.5, 0.0, 1.0, 0.25], shown(30, 40, (0, 0), 1, false)),
            [0.75, 0.5, 1.0, 1.0]
        );
    }

    /// Whether each of `got` is within a thousandth of `want`'s.
    fn near(got: &[f32], want: &[f32]) -> bool {
        got.len() == want.len() && got.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-3)
    }

    #[test]
    fn a_mark_shows_where_its_part_is_in_view_and_is_cut_at_the_pane_s_edges() {
        // A 200 × 100 picture scrolled to (50, 0) in a 100 × 50 rect at (10, 20).
        let view = shown(200, 100, (50, 0), 0, false);
        let mark = part_in(RECT, view, [0.3, 0.1, 0.4, 0.2]).unwrap();
        assert!(
            near(&mark.rect, &[20.0, 30.0, 20.0, 10.0]),
            "{:?}",
            mark.rect
        );
        let uv = ImageInstance::upright([0.3, 0.1, 0.4, 0.2]);
        assert!(near(&mark.uv, &uv), "{:?}", mark.uv);
        // Half in view at the left: cut where the view starts.
        let cut = part_in(RECT, view, [0.2, 0.0, 0.3, 0.1]).unwrap();
        assert!(near(&cut.rect, &[10.0, 20.0, 10.0, 10.0]), "{:?}", cut.rect);
        let uv = ImageInstance::upright([0.25, 0.0, 0.3, 0.1]);
        assert!(near(&cut.uv, &uv), "{:?}", cut.uv);
        // Scrolled out of view, or below the rect's bottom: nothing.
        assert!(part_in(RECT, view, [0.0, 0.0, 0.2, 0.1]).is_none());
        assert!(part_in(RECT, view, [0.3, 0.6, 0.4, 0.7]).is_none());
        // Moved by the inset as the picture is.
        let inset = Shown {
            inset: (5, 4),
            ..shown(40, 30, (0, 0), 0, false)
        };
        let moved = part_in(RECT, inset, [0.5, 0.5, 1.0, 1.0]).unwrap();
        assert!(
            near(&moved.rect, &[35.0, 39.0, 20.0, 15.0]),
            "{:?}",
            moved.rect
        );
    }

    fn page() -> PaneImage {
        PaneImage {
            id: 7,
            version: 1,
            keep: true,
            width: 40,
            height: 30,
            pixels: vec![255; 40 * 30 * 4].into(),
        }
    }

    #[test]
    fn marks_go_over_their_picture_in_their_face_s_ink_and_paper() {
        let image = page();
        let marks = [
            ImageMark {
                area: [0.0, 0.0, 0.5, 0.5],
                face: Face::SearchCurrent,
            },
            ImageMark {
                area: [0.5, 0.5, 1.0, 1.0],
                face: Face::SearchMatch,
            },
        ];
        let view = ImageView {
            image: &image,
            dim: false,
            placement: Placement::Shown(shown(40, 30, (0, 0), 0, false)),
            marks: &marks,
            recolour: None,
        };
        let panes = [pane(0, rect(0, 0, 10, 20), 0, PaneContent::Image(view))];
        let mut scene = Scene::new(LIMITS, theme());
        build(&mut scene, &panes, &mut FakeAtlas::default());
        let images = scene.images();
        assert_eq!(images.len(), 3, "the page, then its two marks");
        assert_eq!(images[0].instance.ink[3], 0.0);
        for (draw, face) in images[1..]
            .iter()
            .zip([Face::SearchCurrent, Face::SearchMatch])
        {
            let Picture::Still(image) = &draw.image else {
                panic!("a page does not move");
            };
            assert_eq!(image.id, 7, "the page's own texture");
            assert_eq!(draw.instance.dim, theme().background(face));
            let [r, g, b, _] = theme().foreground(face);
            assert_eq!(draw.instance.ink, [r, g, b, 1.0]);
        }
        assert_eq!(scene.layers()[0].images, 0..3);
    }

    #[test]
    fn a_picture_fitted_to_the_width_draws_no_marks_and_marks_stop_at_their_most() {
        let image = page();
        let mark = ImageMark {
            area: [0.0, 0.0, 0.1, 0.1],
            face: Face::SearchMatch,
        };
        let marks = vec![mark; MAX_MARKS + 5];
        let wide = ImageView {
            image: &image,
            dim: false,
            placement: Placement::Width,
            marks: &marks,
            recolour: None,
        };
        let panes = [pane(0, rect(0, 0, 10, 20), 0, PaneContent::Image(wide))];
        let mut scene = Scene::new(LIMITS, theme());
        build(&mut scene, &panes, &mut FakeAtlas::default());
        assert_eq!(scene.images().len(), 1);
        let shown_view = ImageView {
            image: &image,
            dim: false,
            placement: Placement::Shown(shown(40, 30, (0, 0), 0, false)),
            marks: &marks,
            recolour: None,
        };
        let panes = [pane(
            0,
            rect(0, 0, 10, 20),
            0,
            PaneContent::Image(shown_view),
        )];
        build(&mut scene, &panes, &mut FakeAtlas::default());
        assert_eq!(scene.images().len(), 1 + MAX_MARKS);
    }

    /// The images drawn for `pictures` over a text view of `text`, in a pane of 6 rows of 20 px
    /// by 20 cells of 10, with `blocks` below its lines as (line, px), scrolled by `wheel` base
    /// rows: each one's rect, and its picture's top as a fraction of it.
    fn row_pictures(
        text: &str,
        (blocks, wheel): (&[(usize, u32)], isize),
        pictures: &[crate::pane::RowPicture<'_>],
    ) -> Vec<([f32; 4], f32)> {
        use oso_core::buffer::Buffer;
        use oso_core::display_map::{Block, DisplayPoint};
        use oso_core::editor::Editor;
        use oso_core::frame::PixelGrid;
        use oso_core::window::{Screen, ViewSize};

        use crate::pane::{CursorStyle, TextMarks, TextView};
        use crate::scene::tests::id;

        let mut editor = Editor::with_buffer(Buffer::from_text("t", text));
        editor.set_pixel_grid(PixelGrid::new(10.0, 20.0));
        editor.set_view_size(ViewSize::new(6, 20));
        let buffer = editor.window().buffer();
        let blocks: Vec<Block> = (blocks.iter())
            .map(|&(line, height)| Block {
                line,
                height,
                key: 0,
            })
            .collect();
        editor.set_blocks(buffer, 0..usize::MAX, &blocks);
        let window = editor.window().id();
        editor.scroll_view(window, wheel);
        let mut screen = Screen::default();
        editor.screen(&mut screen);
        let display = editor.current().1.display();
        let view = TextView {
            display,
            buffer: id(),
            revision: 1,
            screen: &screen,
            cursor: DisplayPoint::new(1000, 0),
            cursor_style: CursorStyle::Box,
            others: &[],
            preedit: None,
            fills: &[],
            labels: &[],
            whitespace: false,
            flash: None,
            highlights: None,
            marks: TextMarks::NONE,
            styled: false,
            bold: false,
            sprites: Default::default(),
            pictures,
            secret: false,
            looks: &[],
        };
        let panes = [pane(0, rect(0, 0, 6, 20), 0, PaneContent::Text(view))];
        let mut scene = Scene::new(LIMITS, theme());
        build(&mut scene, &panes, &mut FakeAtlas::default());
        (scene.images().iter())
            .map(|draw| (draw.instance.rect, draw.instance.uv[1]))
            .collect()
    }

    /// A picture `height` px tall over row `row` from `column`, 40 px wide.
    fn over<'a>(image: &'a PaneImage, row: usize, column: usize, height: u32) -> RowPicture<'a> {
        RowPicture {
            row,
            column,
            image,
            width: 40,
            height,
            turns: 0,
            flipped: false,
            tile: None,
            faded: 0.0,
        }
    }

    #[test]
    fn a_text_views_pictures_show_from_their_column_as_tall_as_their_row_cut_at_the_pane() {
        let image = page();
        // Rows of 20 px and cells of 10, past an 8 px margin. `a`, its block of 30 px, `b`,
        // `c`, its block of 45 px 90–135, cut at the pane's 120, and `d`.
        let text = ("a\nb\nc\nd\n", (&[(0, 30), (2, 45)][..], 0));
        let shown = |pictures: &[RowPicture<'_>]| -> Vec<[f32; 4]> {
            let drawn = row_pictures(text.0, text.1, pictures);
            drawn.into_iter().map(|(rect, _)| rect).collect()
        };
        // Whole, as tall as its row, from column 4; at the pane's right edge.
        assert_eq!(shown(&[over(&image, 1, 4, 30)]), [[48.0, 28.0, 40.0, 30.0]]);
        assert_eq!(
            shown(&[over(&image, 1, 18, 30)]),
            [[188.0, 28.0, 20.0, 30.0]]
        );
        // Its row cut at the pane's bottom: its top 30 px of 45.
        assert_eq!(shown(&[over(&image, 4, 4, 45)]), [[48.0, 98.0, 40.0, 30.0]]);
        // Past the screen's rows or the pane's columns, nothing.
        assert!(shown(&[over(&image, 9, 4, 30), over(&image, 1, 20, 30)]).is_empty());
    }

    #[test]
    fn a_faded_picture_looks_as_faded_on_a_dark_and_a_light_background() {
        use super::faded_over;
        let near = |a: f32, b: f32| assert!((a - b).abs() < 0.002, "{a} for {b}");
        for grey in [0.0, 0.01, 0.5, 1.0] {
            near(faded_over([grey, grey, grey, 1.0], 0.0), 0.0);
            near(faded_over([grey, grey, grey, 1.0], 1.0), 1.0);
        }
        // White at 40% over black is sRGB's 0.4, and black at 40% over white its 0.6.
        near(
            faded_over([0.0, 0.0, 0.0, 1.0], 0.6),
            1.0 - 0.4_f32.powf(2.2),
        );
        near(faded_over([1.0, 1.0, 1.0, 1.0], 0.6), 0.6_f32.powf(2.2));
    }

    #[test]
    fn a_picture_the_views_top_cuts_by_a_vscroll_shows_its_rest() {
        let image = page();
        // A block of 200 px below `a`, taller than the pane: two base rows of the wheel go
        // 40 px down, into it, 20 px past its top.
        let drawn = row_pictures("a\nb\n", (&[(0, 200)], 2), &[over(&image, 0, 0, 200)]);
        assert_eq!(drawn.len(), 1);
        let (rect, top) = drawn[0];
        assert_eq!(rect, [8.0, 8.0, 40.0, 120.0], "cut to the pane");
        assert!((top - 0.1).abs() < 1e-6, "from 20 px of 200 down: {top}");
    }
}
