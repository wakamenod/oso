//! A pane that shows a picture (ADR 0206, B3c; ADR 0231): from the pane's top left, as wide as
//! the pane with its height to scale, or turned, flipped, sized and scrolled as image-mode shows
//! it, cut at the pane's edges, coloured again as a PDF's midnight or themed mode says (ADR
//! 0231, step 5e-2), dimmed half way to the text's background when asked, with its marks over
//! it, such as a PDF search's matches (ADR 0231, step 6b); a column of small pictures, one a
//! row, as a list's icons; and a text view's pictures over its blocks' rows (step 8).
//!
//! Must not depend on: `text_pane` or `grid_pane`; a picture has no text.

use oso_core::frame::CellRect;

use super::{Draws, recolour};
use crate::image::{ImageDraw, ImageInstance, MAX_IMAGES, MAX_MARKS};
use crate::pane::{Face, ImageMark, ImageView, PaneImage, Placement, RowPicture, Shown, TextView};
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
        image: image.clone(),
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
    (rect, shown): (oso_core::frame::PixelRect, Shown),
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
            image: image.clone(),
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
/// places those rows of its screen, as their tops and heights say (ADR 0246), from its column,
/// cut at the pane's edges and to its rows, while there is room for them. A block's rows above
/// the view are taken as high as its first row in view, and that row's part above the view's
/// top, a `vscroll`'s, is cut too.
pub(super) fn draw_row_pictures(draws: &mut Draws, view: &TextView<'_>, layout: &Layout) {
    let cell = layout.cell_width();
    for picture in view.pictures {
        if pictures(draws) >= MAX_IMAGES {
            return;
        }
        let rows = picture.row..picture.row + picture.rows;
        let Some(mut rect) = layout.rows_px(view.screen, rows) else {
            continue;
        };
        #[expect(
            clippy::cast_precision_loss,
            reason = "a column within a pane fits an f32's mantissa"
        )]
        let indent = picture.column as f32 * cell;
        if indent >= rect.width {
            continue;
        }
        (rect.x, rect.width) = (rect.x + indent, rect.width - indent);
        let first = view
            .screen
            .rows()
            .get(picture.row)
            .map_or(0, |row| row.height);
        let above = above_px(picture, first, view.screen.vscroll());
        let shown = Shown {
            width: picture.width,
            height: picture.height,
            scroll: (0, above),
            turns: picture.turns,
            flipped: picture.flipped,
            inset: (0, 0),
        };
        if let Some(instance) = shown_in(rect, shown) {
            draws.images.push(ImageDraw {
                image: picture.image.clone(),
                instance,
            });
        }
    }
}

/// How many pixels of `picture`'s top are above the view: its block's rows above it, each
/// `first` tall as its first row in view, and, if that is the view's first, that row's pixels
/// above the view's top, a `vscroll`'s (ADR 0246).
fn above_px(picture: &RowPicture<'_>, first: u32, vscroll: u32) -> u32 {
    let cut = if picture.row == 0 { vscroll } else { 0 };
    u32::try_from(picture.above)
        .unwrap_or(u32::MAX)
        .saturating_mul(first)
        .saturating_add(cut)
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
        ink: [0.0; 4],
        fore: [0.0; 4],
        back: [0.0; 4],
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
        ink: [0.0; 4],
        fore: [0.0; 4],
        back: [0.0; 4],
    })
}

/// Where a picture goes in `rect` as `shown` says: the part of it in view from its scroll,
/// from the top left moved by its inset, and which point of the picture each corner of that
/// part shows. None when none of it is in view.
fn shown_in(rect: oso_core::frame::PixelRect, shown: Shown) -> Option<ImageInstance> {
    part_in(rect, shown, [0.0, 0.0, 1.0, 1.0])
}

/// As [`shown_in`], for the `part` of the picture as shown, its left, top, right and bottom as
/// fractions of it: where what is in view of that part goes, and which points it shows.
fn part_in(
    rect: oso_core::frame::PixelRect,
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
    use crate::pane::{Face, ImageMark, ImageView, PaneContent, PaneImage, Placement, Shown};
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
            assert_eq!(draw.image.id, 7, "the page's own texture");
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

    /// A text view over 8 lines with `pictures` over its rows, in a pane of 6 rows by 20.
    fn row_pictures(pictures: &[crate::pane::RowPicture<'_>]) -> Vec<[f32; 4]> {
        use oso_core::buffer::Buffer;
        use oso_core::display_map::DisplayPoint;
        use oso_core::window::ViewTop;

        use crate::pane::{CursorStyle, TextMarks, TextView};
        use crate::scene::tests::{id, screen_of};

        let buffer = Buffer::from_text("t", "a\nb\nc\nd\ne\nf\ng\nh");
        let view = TextView {
            display: buffer.display(),
            buffer: id(),
            revision: 1,
            screen: screen_of(&buffer.display(), ViewTop::default()),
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
            sprites: Default::default(),
            pictures,
        };
        let panes = [pane(0, rect(0, 0, 6, 20), 0, PaneContent::Text(view))];
        let mut scene = Scene::new(LIMITS, theme());
        build(&mut scene, &panes, &mut FakeAtlas::default());
        scene
            .images()
            .iter()
            .map(|draw| draw.instance.rect)
            .collect()
    }

    #[test]
    fn a_text_views_pictures_show_from_their_column_cut_to_their_rows_and_the_pane() {
        use crate::pane::RowPicture;

        let image = page();
        let at = |row, rows, above, column| RowPicture {
            row,
            rows,
            above,
            column,
            image: &image,
            width: 40,
            height: 30,
            turns: 0,
            flipped: false,
        };
        // Rows are 20 px high and cells 10 px wide, past an 8 px margin: whole, from row 1 and
        // column 4.
        assert_eq!(row_pictures(&[at(1, 2, 0, 4)]), [[48.0, 28.0, 40.0, 30.0]]);
        // Its block's first row above the view: its bottom 10 px show.
        assert_eq!(row_pictures(&[at(0, 1, 1, 4)]), [[48.0, 8.0, 40.0, 10.0]]);
        // Cut to the one row it covers, the view's last; and at the pane's right edge.
        assert_eq!(row_pictures(&[at(5, 1, 0, 4)]), [[48.0, 108.0, 40.0, 20.0]]);
        assert_eq!(
            row_pictures(&[at(1, 2, 0, 18)]),
            [[188.0, 28.0, 20.0, 30.0]]
        );
        // Past the pane's rows or columns, nothing.
        assert!(row_pictures(&[at(6, 2, 0, 4), at(1, 2, 0, 20)]).is_empty());
    }

    #[test]
    fn a_pictures_part_above_the_view_counts_a_vscroll_on_its_first_row() {
        use crate::pane::RowPicture;

        let image = page();
        let at = |row, above| RowPicture {
            row,
            rows: 1,
            above,
            column: 0,
            image: &image,
            width: 40,
            height: 30,
            turns: 0,
            flipped: false,
        };
        // Two of its block's rows above, 7 px each, and 3 px of the first in view (ADR 0246).
        assert_eq!(super::above_px(&at(0, 2), 7, 3), 17);
        assert_eq!(super::above_px(&at(0, 0), 7, 3), 3);
        assert_eq!(
            super::above_px(&at(2, 0), 7, 3),
            0,
            "not the view's first row"
        );
    }
}
