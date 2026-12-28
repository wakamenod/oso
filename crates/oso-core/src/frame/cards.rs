//! Cards in pixels (ADR 0298, "Pixel gaps"): the frame laid out from its surface's pixels, a
//! gap around and between the tiled windows and a padding inside each, and the map between
//! pixels and cells, which goes through the origin of the window a cell is in.
//!
//! Must not depend on: `editor`, `command`, or any GPU or window-system type; these are pure
//! functions of pixels and cells.

use super::splits::px::{Px, px_of, window_in};
use super::{
    AREA_LEAST, AreaColumns, CellRect, FrameLayout, FrameSize, MARGIN, Part, PixelGrid, PixelRect,
    SIDE_LEAST, Side, SideColumns, Splits, Way, WindowLine, WindowRegions,
};
use crate::window::WindowId;

/// The pixels a frame keeps around its tiled windows while they are cards (ADR 0298), in whole
/// physical pixels: `gap` between two cards and at the frame's edges, and `padding` inside a
/// card's edge, above and below its cells, and `sides` at its left and right (ADR 0298, as
/// amended).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Cards {
    pub gap: u32,
    pub padding: u32,
    pub sides: u32,
}

impl Cards {
    /// The pixels inside a card's edge at each end along `way`.
    pub(super) fn inside(self, way: Way) -> u32 {
        match way {
            Way::Across => self.sides,
            Way::Down => self.padding,
        }
    }
}

/// A box of whole physical pixels on the surface.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct PxBox {
    pub(super) x: u32,
    pub(super) y: u32,
    pub(super) w: u32,
    pub(super) h: u32,
}

impl PxBox {
    /// Its first pixel along `way`.
    pub(super) fn start(self, way: Way) -> u32 {
        match way {
            Way::Across => self.x,
            Way::Down => self.y,
        }
    }

    /// Its pixels along `way`.
    pub(super) fn len(self, way: Way) -> u32 {
        match way {
            Way::Across => self.w,
            Way::Down => self.h,
        }
    }

    /// The part of it `len` pixels long from `start` along `way`, all of it across.
    pub(super) fn part(self, way: Way, start: u32, len: u32) -> Self {
        match way {
            Way::Across => Self {
                x: start,
                w: len,
                ..self
            },
            Way::Down => Self {
                y: start,
                h: len,
                ..self
            },
        }
    }

    fn contains(self, x: f64, y: f64) -> bool {
        let x0 = f64::from(self.x);
        let y0 = f64::from(self.y);
        (x0..x0 + f64::from(self.w)).contains(&x) && (y0..y0 + f64::from(self.h)).contains(&y)
    }
}

/// Lays `frame` out as `cards` on its surface's pixels: `gap` at its edges, the tiled windows'
/// cards, a gap, then the echo area's row, the pixels whole cells leave over at the right and the
/// bottom. The side window and the browser area are cards at the tree's left and right, as
/// [`super::layout_into`] lays them out in cells. `frame.size` becomes the cells laid out.
pub(super) fn lay_out(
    frame: &mut FrameLayout,
    cards: Cards,
    (splits, side, area): (&Splits, Option<SideColumns>, Option<AreaColumns<'_>>),
    keep: WindowId,
    gutter: &dyn Fn(WindowId) -> usize,
) {
    let px = Px {
        cards,
        cell: [frame.cell_width, frame.cell_height],
        header: frame.header_px(),
    };
    let [cell_w, cell_h] = px.cell;
    let (gap, pad) = (cards.gap, cards.sides);
    let inner = [
        frame.surface[0].saturating_sub(2 * gap),
        frame.surface[1].saturating_sub(2 * gap),
    ];
    // The echo area's row, while it and the gap above it leave the cards a row: a gap is its
    // cost as much as the row is, or a big gap on a small surface pushes it past the bottom.
    let echo_rows = frame.echo_rows((inner[1].saturating_sub(gap) / cell_h) as usize);
    let echo_px = if echo_rows > 0 { cell_h + gap } else { 0 };
    let mut tree = PxBox {
        x: gap,
        y: gap,
        w: inner[0],
        h: inner[1].saturating_sub(echo_px),
    };
    let columns = (inner[0] / cell_w) as usize;
    frame.windows.clear();
    // What a card beside the tree leaves it: room for its narrowest, and a gap.
    let room = |tree: PxBox| {
        let least = px_of(splits.least_columns(), cell_w) + splits.chrome(Way::Across, px);
        (tree.w.saturating_sub(gap + 2 * pad + least) / cell_w) as usize
    };
    let column = side.map_or(0, |side| {
        let taken = side.columns.min(room(tree));
        side_card(frame, (side, taken), (&mut tree, px), gutter)
    });
    let area_cells = area.and_then(|area| {
        let want = (columns * usize::from(area.share) + 5_000) / 10_000;
        let taken = want.max(AREA_LEAST).min(room(tree));
        (taken >= AREA_LEAST).then_some((area, taken))
    });
    let area_box = area_cells.map(|(area, taken)| {
        let w = px_of(taken, cell_w) + area.splits.chrome(Way::Across, px);
        tree.w = tree.w.saturating_sub(w + gap);
        PxBox {
            x: tree.x + tree.w + gap,
            w,
            ..tree
        }
    });
    let first = frame.windows.len();
    splits.lay_out_px((tree, [0, column]), (keep, px), gutter, &mut frame.windows);
    let tree_end = end_column(&frame.windows[first..]).max(column);
    match (area, area_box) {
        (Some(area), Some(card)) => {
            // A gap after the tree's last card, so the pixels whole cells leave over go to
            // the frame's right margin.
            let right = right_edge(&frame.windows[first..], px).unwrap_or(tree.x);
            let card = PxBox {
                x: right + gap,
                ..card
            };
            let at = (card, [0, tree_end]);
            area.splits
                .lay_out_px(at, (keep, px), gutter, &mut frame.windows);
        }
        (Some(area), None) => {
            let empty = area.splits.iter().map(|id| (id, WindowRegions::EMPTY));
            frame.windows.extend(empty);
        }
        (None, _) => {}
    }
    echo_under(frame, (tree, gap, cell_h), (echo_rows, columns));
}

/// Pushes the side window's card at the left of `tree`, `taken` columns wide, and takes it and a
/// gap from `tree`, if it keeps the fewest the side window narrows to; or no cells for it.
/// Returns the columns it took.
fn side_card(
    frame: &mut FrameLayout,
    (side, taken): (SideColumns, usize),
    (tree, px): (&mut PxBox, Px),
    gutter: &dyn Fn(WindowId) -> usize,
) -> usize {
    if side.columns == 0 || taken < SIDE_LEAST.min(side.columns) {
        frame.windows.push((side.window, WindowRegions::EMPTY));
        return 0;
    }
    let w = px_of(taken, px.cell[0]) + 2 * px.cards.sides;
    let card = PxBox { w, ..*tree };
    let regions = window_in((card, [usize::MAX; 2]), [0, 0], px, gutter(side.window));
    frame.windows.push((side.window, regions));
    tree.x += w + px.cards.gap;
    tree.w = tree.w.saturating_sub(w + px.cards.gap);
    taken
}

/// The pixel after the right edge of the last of `windows`' cards.
fn right_edge(windows: &[(WindowId, WindowRegions)], px: Px) -> Option<u32> {
    (windows.iter())
        .filter(|(_, regions)| regions.has_cells())
        .map(|(_, regions)| {
            let x = regions.origin[0] + px_of(regions.outer.column, px.cell[0]);
            x + px_of(regions.outer.columns, px.cell[0]) + px.cards.sides
        })
        .max()
}

/// Lays the echo area's `rows`, `columns` wide, out under the cards in `tree` and a `gap`, on a
/// grid of its own, and takes the frame's size from the cells laid out.
fn echo_under(
    frame: &mut FrameLayout,
    (tree, gap, cell_h): (PxBox, u32, u32),
    (rows, columns): (usize, usize),
) {
    let row = (frame.windows.iter())
        .map(|(_, regions)| regions.outer.row + regions.outer.rows)
        .max()
        .unwrap_or(0);
    frame.echo = CellRect {
        row,
        column: 0,
        rows,
        columns,
    };
    let echo_y = tree.y + tree.h + gap;
    frame.echo_origin = [gap, echo_y.saturating_sub(px_of(row, cell_h))];
    frame.size = FrameSize {
        rows: row + rows,
        columns: columns.max(end_column(&frame.windows)),
    };
}

/// The column after the last of `windows`' cells.
fn end_column(windows: &[(WindowId, WindowRegions)]) -> usize {
    (windows.iter())
        .map(|(_, regions)| regions.outer.column + regions.outer.columns)
        .max()
        .unwrap_or(0)
}

impl PixelGrid {
    /// The same grid with the frame's cell `(0, 0)` at `origin`, in physical pixels: a window's
    /// own under cards (ADR 0298), as [`FrameLayout::origin_at`] gives it.
    pub fn with_origin(self, origin: [u32; 2]) -> Self {
        Self {
            origin: [origin[0] as f32, origin[1] as f32],
            ..self
        }
    }
}

impl FrameLayout {
    /// Takes where each tiled window's status row goes, for the next layout (ADR 0300).
    pub(crate) fn set_line(&mut self, line: WindowLine) {
        self.line = line;
    }

    /// Takes whether the frame has an echo area, for the next layout: none under toasts, whose
    /// windows take its row (ADR 0301, B2).
    pub(crate) fn set_echo_area(&mut self, shown: bool) {
        self.no_echo = !shown;
    }

    /// The echo area's rows in a frame of `rows`: one, while the windows keep one over it.
    pub(super) fn echo_rows(&self, rows: usize) -> usize {
        usize::from(rows > 1 && !self.no_echo)
    }

    /// Takes whether the tiled windows are cards, and their gap and padding, for the next layout
    /// (ADR 0298): `None` lays them out in cells on one grid, with a divider between side by side
    /// windows, as before.
    /// Returns whether they changed.
    pub(crate) fn set_cards(&mut self, cards: Option<Cards>) -> bool {
        let changed = cards != self.cards;
        self.cards = cards;
        changed
    }

    /// Takes the surface's size in physical pixels, which cards are laid out on, for the next
    /// layout.
    pub(crate) fn set_surface(&mut self, width: u32, height: u32) {
        self.surface = [width, height];
    }

    /// Whether it was laid out for a surface of `surface` pixels, as cards, or else for a frame
    /// of `size` cells on the one grid: what the host checks before it lays it out again.
    pub fn fits(&self, size: FrameSize, surface: (u32, u32)) -> bool {
        match self.cards() {
            Some(_) => self.surface == [surface.0, surface.1],
            None => self.size == size,
        }
    }

    /// The physical pixels a header has over its row under cards (ADR 0300, as amended): three
    /// quarters of the height of the font's own line, and what a row of the scaled font, its
    /// name's, has over a cell. None under [`WindowLine::Modeline`], and until the host gives its grid.
    fn header_px(&self) -> u32 {
        match (self.line, self.cell_sizes()) {
            (WindowLine::Header, Some(([_, cell], [_, scaled]))) => {
                (self.line_height * 3 + 2) / 4 + scaled.saturating_sub(cell)
            }
            _ => 0,
        }
    }

    /// The physical pixels over the header's row in the card of a window laid out in `regions`:
    /// 0 without cards, and for a window with no header (ADR 0300, as amended).
    pub fn header_room(&self, regions: &WindowRegions) -> u32 {
        let on_top = regions.header.rows > 0 && regions.header.row < regions.text.row;
        match self.cards() {
            Some(_) if on_top => self.header_px(),
            _ => 0,
        }
    }

    /// The cards it was laid out as, if any: none until the host gives a surface.
    pub fn cards(&self) -> Option<Cards> {
        self.cards
            .filter(|_| self.surface[0] > 0 && self.surface[1] > 0)
    }

    /// Where the frame's cell `(0, 0)` is, in physical pixels, on the grid of the cell at `row`
    /// and `column`: that of the window it is in, or of the echo area, which each have their own
    /// under cards (ADR 0298); the frame's margin for a cell in neither, and for every cell
    /// without cards.
    pub fn origin_at(&self, row: usize, column: usize) -> [u32; 2] {
        if self.cards().is_none() {
            return MARGIN;
        }
        let window = (self.windows.iter())
            .find(|(_, regions)| regions.has_cells() && regions.outer.contains(row, column));
        match window {
            Some((_, regions)) => regions.origin,
            None if self.echo.contains(row, column) => self.echo_origin,
            None => self.base_origin(),
        }
    }

    /// Each tiled window's cells and the echo area's, with their origins, as
    /// [`FrameLayout::origin_at`] gives them: what the renderer places panes by.
    pub fn origins(&self) -> impl Iterator<Item = (CellRect, [u32; 2])> + '_ {
        let windows = (self.windows.iter())
            .filter(|(_, regions)| regions.has_cells())
            .map(|(_, regions)| (regions.outer, regions.origin));
        let echo = (self.echo.rows > 0).then_some((self.echo, self.echo_origin));
        windows.chain(echo)
    }

    /// The origin of the cells in no window nor the echo area, such as a float's: the frame's
    /// gap from its top left under cards, its margin otherwise.
    fn base_origin(&self) -> [u32; 2] {
        self.cards().map_or(MARGIN, |cards| [cards.gap, cards.gap])
    }

    /// `grid` on the grid of the window or echo area `cells` start in, under cards (ADR 0298):
    /// what their pixels are placed by. `grid` as it is without cards.
    pub fn grid_of(&self, grid: PixelGrid, cells: CellRect) -> PixelGrid {
        match self.cards() {
            Some(_) => grid.with_origin(self.origin_at(cells.row, cells.column)),
            None => grid,
        }
    }

    /// The cell the physical pixel at `x` and `y` is in, as the inverse of
    /// [`FrameLayout::origin_at`]: under cards a pixel in a card's padding takes the window's
    /// nearest cell, and one in a gap or the margins gives `None`; without them `grid`'s
    /// [`PixelGrid::cell_at`], the host's.
    pub fn cell_at(&self, grid: PixelGrid, x: f64, y: f64) -> Option<(usize, usize)> {
        let cell = [f64::from(self.cell_width), f64::from(self.cell_height)];
        let along = |pixel: f64, origin: u32, cell: f64| {
            let cells = (pixel - f64::from(origin)) / cell;
            // Saturates at usize::MAX, which no frame reaches.
            (cells.is_finite() && cells >= 0.0).then_some(cells as usize)
        };
        let Some(cards) = self.cards() else {
            return grid.cell_at(x, y);
        };
        let card = (self.windows.iter())
            .filter(|(_, regions)| regions.has_cells())
            .find(|(_, regions)| self.card_box(regions, cards).contains(x, y));
        let (outer, origin) = match card {
            Some((_, regions)) => (regions.outer, regions.origin),
            None if self
                .card_box_of(self.echo, self.echo_origin, Cards::default())
                .contains(x, y) =>
            {
                (self.echo, self.echo_origin)
            }
            None => return None,
        };
        let clamp = |pixel: f64, origin: u32, cell: f64, first: usize, count: usize| {
            let at = along(pixel, origin, cell).unwrap_or(0);
            at.clamp(first, first + count.max(1) - 1)
        };
        Some((
            clamp(y, origin[1], cell[1], outer.row, outer.rows),
            clamp(x, origin[0], cell[0], outer.column, outer.columns),
        ))
    }

    /// The window whose edge a drag from the physical pixel at `x` and `y` moves, on the host's
    /// `grid`, and the way it moves it (ADR 0298): under cards, a pixel in the gap after a card
    /// is that window's, [`Way::Across`] at its right and [`Way::Down`] under it; without them,
    /// a divider's column is its window's, across. None anywhere else: a cell, a padding or the
    /// frame's margin before the first card.
    pub fn gap_at(&self, grid: PixelGrid, x: f64, y: f64) -> Option<(WindowId, Way)> {
        let Some(cards) = self.cards() else {
            let (row, column) = self.cell_at(grid, x, y)?;
            let hit = self.hit(row, column)?;
            return (hit.part == Part::Divider).then_some((hit.window, Way::Across));
        };
        if self.cell_at(grid, x, y).is_some() {
            return None;
        }
        let tiled = (self.windows.iter())
            .filter(|(id, regions)| regions.has_cells() && !self.is_docked(*id))
            .map(|(id, regions)| (*id, self.card_box(regions, cards)));
        let before = |(_, card): &(WindowId, PxBox), across: bool| {
            let (x0, y0) = (f64::from(card.x), f64::from(card.y));
            let (x1, y1) = (x0 + f64::from(card.w), y0 + f64::from(card.h));
            if across {
                x1 <= x && (y0..y1).contains(&y)
            } else {
                y1 <= y && (x0..x1).contains(&x)
            }
        };
        let gap = f64::from(cards.gap);
        let near = |(_, card): &(WindowId, PxBox), across: bool| {
            let end = if across {
                f64::from(card.x + card.w)
            } else {
                f64::from(card.y + card.h)
            };
            (if across { x } else { y }) - end <= gap
        };
        [true, false].into_iter().find_map(|across| {
            let way = if across { Way::Across } else { Way::Down };
            tiled
                .clone()
                .filter(|card| before(card, across) && near(card, across))
                .min_by(|a, b| {
                    let distance = |(_, card): &(WindowId, PxBox)| {
                        if across {
                            x - f64::from(card.x + card.w)
                        } else {
                            y - f64::from(card.y + card.h)
                        }
                    };
                    distance(a).total_cmp(&distance(b))
                })
                .map(|(window, _)| (window, way))
        })
    }

    /// The pixels from which a drag moves the edge after `window` along `way`, on the host's
    /// `grid` (ADR 0298): under cards, the gap after its card, at its right or under it;
    /// without them, its divider, across only. None for a window with no cells, a docked one,
    /// or one with no divider. Whether an edge follows it is the tree's to say.
    pub(crate) fn edge_area(
        &self,
        grid: PixelGrid,
        window: WindowId,
        way: Way,
    ) -> Option<PixelRect> {
        let regions = self.regions(window)?;
        if !regions.has_cells() || self.is_docked(window) {
            return None;
        }
        let Some(cards) = self.cards() else {
            return (way == Way::Across).then_some(grid.rect(regions.divider?));
        };
        let card = self.card_box(regions, cards);
        let (x, y, w, h) = match way {
            Way::Across => (card.x + card.w, card.y, cards.gap, card.h),
            Way::Down => (card.x, card.y + card.h, card.w, cards.gap),
        };
        #[expect(
            clippy::cast_precision_loss,
            reason = "a surface's pixels are far below f32's whole numbers"
        )]
        Some(PixelRect {
            x: x as f32,
            y: y as f32,
            width: w as f32,
            height: h as f32,
        })
    }

    /// Of the windows `among`, which touch `window` on `side`, the one whose card is nearest to
    /// the physical pixel `at` along that edge: the one it is beside, or past a gap or the last
    /// card the nearest, one that is beside `window`'s card first. The first of two as near.
    pub(crate) fn nearest_card(
        &self,
        window: WindowId,
        among: &[WindowId],
        side: Side,
        at: [i64; 2],
    ) -> Option<WindowId> {
        let cards = self.cards()?;
        let (along, at) = match side.way() {
            Way::Across => (Way::Down, at[1]),
            Way::Down => (Way::Across, at[0]),
        };
        let span = |id: WindowId| {
            let card = self.card_box(self.regions(id)?, cards);
            let start = i64::from(card.start(along));
            Some((start, start + i64::from(card.len(along))))
        };
        let mine = span(window)?;
        (among.iter())
            .filter_map(|&id| Some((id, span(id)?)))
            .min_by_key(|&(_, (start, end))| {
                let apart = end <= mine.0 || mine.1 <= start;
                (apart, (start - at).max(at + 1 - end).max(0))
            })
            .map(|(id, _)| id)
    }

    /// Whether `window` is docked in another (ADR 0170).
    fn is_docked(&self, window: WindowId) -> bool {
        self.docked_in.iter().any(|(docked, _)| *docked == window)
    }

    /// The pixels of the card around `regions`: its cells, its padding and what its header has
    /// over its row.
    fn card_box(&self, regions: &WindowRegions, cards: Cards) -> PxBox {
        let header = self.header_room(regions);
        let card = self.card_box_of(regions.outer, regions.origin, cards);
        PxBox {
            y: card.y.saturating_sub(header),
            h: card.h + header,
            ..card
        }
    }

    /// The card of a window laid out in `regions` whose header has room over its row
    /// ([`FrameLayout::header_room`]), in physical pixels from the frame's cell `(0, 0)` on the
    /// window's grid. None for any other, whose card is its cells and its padding.
    pub fn card_under_header(&self, regions: &WindowRegions) -> Option<PixelRect> {
        let cards = self.cards().filter(|_| self.header_room(regions) > 0)?;
        let card = self.card_box(regions, cards);
        let off = |pixel: u32, origin: u32| (f64::from(pixel) - f64::from(origin)) as f32;
        #[expect(
            clippy::cast_precision_loss,
            reason = "a surface's pixels are far below f32's whole numbers"
        )]
        Some(PixelRect {
            x: off(card.x, regions.origin[0]),
            y: off(card.y, regions.origin[1]),
            width: card.w as f32,
            height: card.h as f32,
        })
    }

    /// The pixels of `cells` on the grid of `origin`, and `cards`' room inside an edge around them.
    fn card_box_of(&self, cells: CellRect, origin: [u32; 2], cards: Cards) -> PxBox {
        let [cell_w, cell_h] = [self.cell_width, self.cell_height];
        PxBox {
            x: (origin[0] + px_of(cells.column, cell_w)).saturating_sub(cards.sides),
            y: (origin[1] + px_of(cells.row, cell_h)).saturating_sub(cards.padding),
            w: px_of(cells.columns, cell_w) + 2 * cards.sides,
            h: px_of(cells.rows, cell_h) + 2 * cards.padding,
        }
    }
}

#[cfg(test)]
mod tests;
