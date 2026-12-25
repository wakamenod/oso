//! Where a toast goes in its anchor (ADR 0301, as amended). A message's is a box in pixels, its
//! text 1.2 times as large as a buffer's, 10 points of room around it, 11 points in from the
//! anchor's edges. The keys tell, and a message whose anchor is too low for the box, are on the
//! grid in the base font.
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.

use oso_core::editor::Editor;
use oso_core::frame::CellRect;
use oso_render::Face;

use super::width::{self, Width};
use super::{LEAST, ROWS, Toast};

/// The room on each side of a boxed toast's text, in points.
const INSIDE: u32 = 10;
/// How far the box is from its anchor's edges, in points.
const OFF: u32 = 11;

/// Where in its anchor a toast goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    /// A message's: the top right, or the bottom right while the cursor is under it.
    TopRight,
    /// The keys tell's: the bottom left, or the top left while the cursor's row is one of its
    /// rows, as a cursor at a line's start is left of its panel.
    BottomLeft,
}

/// A message's box and its text's, each its left, top, width and height in physical pixels from
/// the frame's cell `(0, 0)` on its anchor's grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) struct Boxed {
    pub(in crate::app) panel: [u32; 4],
    pub(in crate::app) text: [u32; 4],
}

/// What a box is measured by, in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Sizes {
    pub(super) cell: [u32; 2],
    pub(super) scaled: [u32; 2],
    /// [`INSIDE`] and [`OFF`].
    pub(super) inside: u32,
    pub(super) off: u32,
}

impl Sizes {
    /// `editor`'s frame's: none until the host gives its grid.
    pub(super) fn of(editor: &Editor) -> Option<Self> {
        let frame = editor.frame();
        let (cell, scaled) = frame.cell_sizes()?;
        Some(Self {
            cell,
            scaled,
            inside: frame.points(INSIDE),
            off: frame.points(OFF),
        })
    }
}

/// The cells of text a row of a toast has at most, and its rows at most.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Room {
    /// At half its anchor, and at 40% of it.
    pub(super) half: usize,
    pub(super) narrow: usize,
    pub(super) rows: usize,
}

impl Room {
    /// On the grid in `anchor`.
    pub(super) fn on_grid(anchor: CellRect) -> Self {
        // A column of the anchor at its right, so the toast stands off the edge.
        let most = |share: usize| {
            (share.max(LEAST).min(anchor.columns.saturating_sub(1))).saturating_sub(2)
        };
        Self {
            half: most(anchor.columns / 2),
            narrow: most(anchor.columns * 2 / 5),
            rows: anchor.rows.min(ROWS),
        }
    }

    /// In a box in `anchor`: the same shares of its width, and [`LEAST`] of its cells, in the
    /// scaled font's.
    pub(super) fn in_box(anchor: CellRect, sizes: Sizes) -> Self {
        let ([cell_width, cell_height], [wide, high]) = (sizes.cell, sizes.scaled);
        let px = |cells: usize, cell: u32| cells.saturating_mul(cell as usize);
        let (inside, off) = (2 * sizes.inside as usize, 2 * sizes.off as usize);
        let whole = px(anchor.columns, cell_width);
        let most = |share: usize| {
            let outer = (share.max(px(LEAST, cell_width))).min(whole.saturating_sub(off));
            outer.saturating_sub(inside) / (wide as usize).max(1)
        };
        let height = px(anchor.rows, cell_height).saturating_sub(off + inside);
        Self {
            half: most(whole / 2),
            narrow: most(whole * 2 / 5),
            // A message of two rows is drawn on the grid where only one fits.
            rows: if height >= ROWS * high as usize {
                ROWS
            } else {
                0
            },
        }
    }
}

/// The cells of text a row of a message's toast in `anchor` has at most, and its rows.
#[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
pub(in crate::app) fn room(editor: &Editor, anchor: CellRect) -> (usize, usize) {
    let boxed = Sizes::of(editor).map(|sizes| Room::in_box(anchor, sizes));
    let room = (boxed.filter(|room| room.rows > 0)).unwrap_or_else(|| Room::on_grid(anchor));
    (room.half, room.rows)
}

impl Toast {
    /// The toast of `text`, after a mark of `taken` cells, in `anchor`: as wide as it needs, at
    /// most what `width` lets it take or [`LEAST`], whichever is more, at its top right, or its
    /// bottom right where `cursor` is under that. `None` where the anchor has no room.
    pub(super) fn placed(
        anchor: CellRect,
        text: (&str, usize, Width),
        cursor: Option<CellRect>,
        sizes: Option<Sizes>,
    ) -> Option<Self> {
        (sizes.and_then(|sizes| Self::in_box(anchor, text, cursor, sizes)))
            .or_else(|| Self::placed_in(anchor, text, cursor, Place::TopRight))
    }

    /// As [`Self::placed`], in a box off the grid, its text in the scaled font. `None` where the
    /// anchor has no height or no columns for it.
    fn in_box(
        anchor: CellRect,
        (text, taken, width): (&str, usize, Width),
        cursor: Option<CellRect>,
        sizes: Sizes,
    ) -> Option<Self> {
        let room = Room::in_box(anchor, sizes);
        if room.half <= taken || room.rows == 0 {
            return None;
        }
        let (rows, count, cut, widest) = width::rows(text, taken, room, width);
        if count == 0 {
            return None;
        }
        let ([cell_width, cell_height], [wide, high]) = (sizes.cell, sizes.scaled);
        let px = |cells: usize, cell: u32| u32::try_from(cells).ok()?.checked_mul(cell);
        let words = [px(widest, wide)?, px(count, high)?];
        let size = words.map(|words| words + 2 * sizes.inside);
        let (left, top) = (px(anchor.column, cell_width)?, px(anchor.row, cell_height)?);
        let right = left + px(anchor.columns, cell_width)?;
        let bottom = top + px(anchor.rows, cell_height)?;
        // In from the anchor's edges, whole in it.
        let x = right.checked_sub(sizes.off + size[0])?;
        let last = bottom.checked_sub(sizes.off + size[1])?;
        if x < left || last < top {
            return None;
        }
        let covered = |y: u32| {
            let (row, column) = (y / cell_height, x / cell_width);
            CellRect {
                row: row as usize,
                column: column as usize,
                rows: ((y + size[1]).div_ceil(cell_height) - row) as usize,
                columns: ((x + size[0]).div_ceil(cell_width) - column) as usize,
            }
        };
        let first = top + sizes.off;
        let under = cursor.is_some_and(|cursor| overlap(cursor, covered(first)));
        let y = if under { last } else { first };
        let outer = covered(y);
        Some(Self {
            anchor,
            outer,
            inner: outer,
            boxed: Some(Boxed {
                panel: [x, y, size[0], size[1]],
                text: [x + sizes.inside, y + sizes.inside, words[0], words[1]],
            }),
            rows,
            count,
            cut,
            error: false,
            mark: "",
            words: Face::Text,
            about: false,
            on_page: false,
            tell: false,
        })
    }

    /// As [`Self::placed`], at `place`, at most half the anchor's columns.
    pub(super) fn placed_at(
        anchor: CellRect,
        (text, taken): (&str, usize),
        cursor: Option<CellRect>,
        place: Place,
    ) -> Option<Self> {
        Self::placed_in(anchor, (text, taken, Width::Half), cursor, place)
    }

    /// As [`Self::placed`], at `place`.
    pub(super) fn placed_in(
        anchor: CellRect,
        (text, taken, width): (&str, usize, Width),
        cursor: Option<CellRect>,
        place: Place,
    ) -> Option<Self> {
        let room = Room::on_grid(anchor);
        if room.half <= taken {
            return None;
        }
        let (rows, count, cut, widest) = width::rows(text, taken, room, width);
        if count == 0 {
            return None;
        }
        let outer_columns = widest + 2;
        // On the frame's top row a panel hangs from the frame's edge, as a prompt's does
        // (ADR 0075); a toast floats a row lower, its edge whole, where the anchor has the rows.
        let below_edge = usize::from(anchor.row == 0 && anchor.rows > count);
        let top_row = anchor.row + below_edge;
        let bottom_row = anchor.row + anchor.rows - count;
        let (column, first, second) = match place {
            Place::TopRight => {
                let right = anchor.column + anchor.columns - 1;
                (right - outer_columns, top_row, bottom_row)
            }
            Place::BottomLeft => (anchor.column + 1, bottom_row, top_row),
        };
        let first = CellRect {
            row: first,
            column,
            rows: count,
            columns: outer_columns,
        };
        let under = |cursor: CellRect| match place {
            Place::TopRight => overlap(cursor, first),
            Place::BottomLeft => {
                cursor.row < first.row + first.rows && first.row < cursor.row + cursor.rows
            }
        };
        let outer = if cursor.is_some_and(under) {
            CellRect {
                row: second,
                ..first
            }
        } else {
            first
        };
        let inner = CellRect {
            column: outer.column + 1,
            columns: widest,
            ..outer
        };
        Some(Self {
            anchor,
            outer,
            inner,
            boxed: None,
            rows,
            count,
            cut,
            error: false,
            mark: "",
            words: Face::Text,
            about: false,
            on_page: false,
            tell: place == Place::BottomLeft,
        })
    }
}

/// Whether two rectangles share a cell.
fn overlap(a: CellRect, b: CellRect) -> bool {
    a.row < b.row + b.rows
        && b.row < a.row + a.rows
        && a.column < b.column + b.columns
        && b.column < a.column + a.columns
}
