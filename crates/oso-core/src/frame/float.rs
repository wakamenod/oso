//! Where a float goes over the frame: a prompt's panel and a completion's list, a seventh of the
//! way down their anchor, both on the window's gutter and text together, so that line
//! numbers never move one (ADR 0072, ADR 0075, ADR 0076, ADR 0097); a float at point under
//! or over the cursor's row, in the window's text area (ADR 0138); and a float that shows a
//! buffer, at a place its owner gives (ADR 0193). Each is placed in an *anchor*, the rectangle
//! its family is given (ADR 0315); the caller chooses it, and this module only places in it.
//!
//! Must not depend on: `editor`, `command`, or any GPU or window-system type.

use super::CellRect;

mod list;

#[cfg(test)]
pub(crate) use list::ROOM_ROWS;
pub use list::list_top;
#[cfg(test)]
use list::{Ends, completion_rows};
pub(crate) use list::{completion_regions, list_regions};

/// What a float is, for where it goes (ADR 0315): each family is placed in the anchor the
/// editor gives it. What the person's own command asks is on the editing area, the tiled area less
/// the browser area, whichever window is selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FloatFamily {
    /// What the person's own command reads in a field: a prompt, a question, a draft. It is
    /// placed on the editing area, or the tiled area where that lacks its 44 columns and 2 a side.
    Ask,
    /// What the person's own command reads from a list: a date, a menu. It is placed as an ask is,
    /// with 64 columns.
    List,
    /// What the person's own command reads with completion (ADR 0076), and the key list after a
    /// prefix. It is placed as a list is, 72 to 96 columns wide where the anchor has them.
    Completion,
    /// What the person's own command shows: a buffer float, a floating terminal. It is placed beside
    /// the side window as an ask is, while that leaves 80 columns of text, or on the editing area.
    View,
    /// A picture of a conversation's, which the person opened (ADR 0325). It is placed on the
    /// editing area less the side window at its left, as a picture is large and the pane would be
    /// under it, or on the whole of it where that leaves fewer than a prompt's 44 columns.
    Picture,
    /// What someone else asks, once the person went to it: a native session's questions float
    /// (ADR 0310), or a prompt an agent or a page asks with (ADR 0315). It is placed on the window
    /// it is about, the one beneath it or its host for a docked one, while that has room for a
    /// prompt's 44 columns and 2 a side, and 5 rows; as an ask is otherwise.
    Request,
    /// What oso says: a message's toast (ADR 0301). It is placed on the float that holds the
    /// keys, or else on the selected window while that has room for its 30 columns and 2 a side.
    Tell,
    /// What the window's own state shows along its bottom: the search card (ADR 0301, ADR 0315).
    /// It is anchored as a tell is.
    Card,
}

/// The fewest columns an anchor a prompt's float is placed in leaves it, before a wider one is
/// taken (ADR 0315).
pub(crate) const PROMPT_COLUMNS: usize = 44;

/// The fewest columns a toast takes, while its anchor allows (ADR 0301, ADR 0315).
pub(crate) const TELL_COLUMNS: usize = 30;

/// The fewest columns a list's float takes, a date's or a buffer float's at completion's place,
/// while its anchor allows (ADR 0315).
pub(crate) const LIST_COLUMNS: usize = 64;

/// The cells a float takes over the frame (ADR 0072, ADR 0075).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FloatRegions {
    /// All of it: the cells its panel covers, padding included.
    pub outer: CellRect,
    /// What it shows, inside the padding: the label's rows, the gap and the answer's row, or
    /// a float at point's rows ([`at_point`]). The same as `outer` where no padding fits.
    pub inner: CellRect,
    /// Whether a row of padding goes right above the answer's row: between the label and the
    /// answer, or at the top of a completion's float.
    pub gap: bool,
    /// The rows of candidates below the answer's padding, as wide as `inner` (ADR 0076), or
    /// its left 2/5 beside a preview (ADR 0088). Empty with none, or where the frame has no
    /// room for them.
    pub candidates: CellRect,
    /// Where the selected candidate's preview goes, right of the candidates past a column
    /// that divides them, in the candidates' rows (ADR 0088). Empty with none, or where the
    /// candidates would get fewer than [`MIN_LIST_COLUMNS`].
    pub preview: CellRect,
    /// The pixels it is drawn below its cells, above them if negative: what puts a float at
    /// point at the pixel edge of a row off the frame's grid (ADR 0246). Less than a cell; 0
    /// for every other float.
    pub shift: i32,
}

/// The fewest columns the candidates keep beside a preview; with fewer, the preview goes.
pub const MIN_LIST_COLUMNS: usize = 20;

impl FloatRegions {
    /// Whether a row of padding goes right below what it shows: below the answer, before any
    /// candidates.
    pub fn padded_below(&self) -> bool {
        let end = self.inner.row + self.inner.rows;
        if self.candidates.rows > 0 {
            self.candidates.row > end
        } else {
            self.outer.row + self.outer.rows > end
        }
    }

    /// Whether a row of padding goes below the candidates.
    pub fn candidates_padded(&self) -> bool {
        self.candidates.rows > 0
            && self.outer.row + self.outer.rows > self.candidates.row + self.candidates.rows
    }

    /// The row its keys are said on (ADR 0315, as amended): the first of the padding below what it
    /// shows, if there is any.
    pub fn keys_row(&self) -> Option<usize> {
        let end = if self.candidates.rows > 0 {
            self.candidates.row + self.candidates.rows
        } else {
            self.inner.row + self.inner.rows
        };
        (self.outer.row + self.outer.rows > end).then_some(end)
    }

    /// The cells a field on the last row of the inner cells may reach into: the padding at
    /// its sides, and the rows of padding above and below it where they are (ADR 0075).
    pub(crate) fn field_room(&self) -> CellRect {
        let (outer, inner) = (self.outer, self.inner);
        let row = inner.row + inner.rows.saturating_sub(1);
        let above = usize::from(self.gap);
        CellRect {
            row: row - above,
            column: outer.column,
            rows: above + 1 + usize::from(self.padded_below()),
            columns: outer.columns,
        }
    }
}

/// The columns an ask's float takes, while its anchor allows (ADR 0315).
const ASK_COLUMNS: usize = 68;

/// The columns a float keeps from each edge of its anchor.
pub(crate) const FLOAT_EDGE: usize = 2;

/// The columns of padding on each side of what a float shows, while it is wide enough.
const FLOAT_SIDE: usize = 2;

/// Where a float with `rows` rows of label goes in `area`, its anchor (ADR 0315), centered
/// across it whatever the windows' layout, with its top on the row a completion's float starts
/// on (ADR 0026, ADR 0075, ADR 0097, ADR 0112, ADR 0241). It takes [`ASK_COLUMNS`], or fewer so
/// that it never comes closer than 2 to an edge. A row of padding comes above the label, and
/// below it a row of padding, the answer's row and a row of padding, with 2 columns of padding
/// on each side. A float that does not fit below that row moves up as far as it must; on the
/// anchor's top row it hangs from the top edge, where the margin above pads it instead.
/// There a small frame gives up the padding below first, then the gap, then the label's rows;
/// with one row of text left, the label and the answer share it. It is never taller than the
/// anchor, so the bottom modelines and the echo area stay in view.
pub fn float_regions(area: CellRect, rows: usize) -> FloatRegions {
    answer_regions(area, rows, (0, false), false)
}

/// [`float_regions`] for a float whose answer will take `extra` rows more than one, as a review
/// draft's does (ADR 0122): placed as high as that height needs, which the caller then grows
/// into. With `low`, its bottom is a row above the anchor's instead, its top padded, for a
/// prompt whose owner asked for it (ADR 0241, as amended). With `keys`, a row more below holds its
/// keys (ADR 0315, as amended).
pub(crate) fn float_regions_for(
    area: CellRect,
    rows: usize,
    (extra, low): (usize, bool),
    keys: bool,
) -> FloatRegions {
    answer_regions(area, rows, (extra, low), keys)
}

/// The share of its anchor's columns a list with a preview takes, and a buffer float at
/// completion's place, in hundredths.
const WIDE_HUNDREDTHS: usize = 62;

/// A share of a float's anchor, in hundredths: at most 100 (ADR 0193).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Percent(u8);

impl Percent {
    /// `percent` hundredths, or all of it past 100.
    pub const fn new(percent: u8) -> Self {
        Self(if percent > 100 { 100 } else { percent })
    }

    /// The hundredths it stands for, from 0 to 100.
    pub const fn get(self) -> u8 {
        self.0
    }
}

/// How many columns or rows of text a buffer float shows: at most `max`, and at most `share`
/// of its anchor's, but at least `least`, as the floating terminal's 100 columns are
/// (ADR 0193, ADR 0202). The room the frame leaves caps it all the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Bound {
    pub max: usize,
    pub share: Percent,
    pub least: usize,
}

impl Bound {
    /// What it allows of `total`, at least 1.
    fn of(self, total: usize) -> usize {
        let share = total.saturating_mul(usize::from(self.share.get())) / 100;
        self.max.min(share).max(self.least).max(1)
    }
}

/// Where a buffer float goes, and how large it is, fixed from the moment it opens whatever its
/// text holds (ADR 0193).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FloatPlace {
    /// Centred on its anchor, with columns and rows of text each a cap and a share.
    Centred { columns: Bound, rows: Bound },
    /// Centred, 62% of its anchor's columns wide and at least 64, with `rows` rows of text: as wide
    /// as a completion's float was before ADR 0076's "Smaller and higher, as amended".
    CompletionPlace { rows: usize },
    /// Centred across its anchor and at its top, as [`FloatPlace::Centred`] is sized
    /// (ADR 0202).
    Top { columns: Bound, rows: Bound },
    /// Centred across its anchor and at its bottom, as [`FloatPlace::Centred`] is sized
    /// (ADR 0202).
    Bottom { columns: Bound, rows: Bound },
}

/// The rows a buffer float keeps from the top and the bottom of its anchor.
const BUFFER_FLOAT_EDGE_ROWS: usize = 1;

/// Where a buffer float at `place` goes in `area`, its anchor (ADR 0193, ADR 0315): its text
/// with a column of padding at each side, as a completion's float has, and a row of padding
/// above and below where they fit, for its title and keys on its edges.
/// It never comes closer than 2 columns or 1 row to an edge, nor is it taller than the anchor;
/// a small one gives up rows first. At the top or the bottom (ADR 0202), it keeps that
/// one row from its edge. `candidates` and `preview` are empty.
pub(crate) fn buffer_float_regions(area: CellRect, place: FloatPlace) -> FloatRegions {
    let text = area;
    let (columns, wanted_rows) = match place {
        FloatPlace::Centred { columns, rows }
        | FloatPlace::Top { columns, rows }
        | FloatPlace::Bottom { columns, rows } => {
            let room = text.columns.saturating_sub(2 * FLOAT_EDGE);
            let room = if room == 0 { text.columns } else { room };
            ((columns.of(text.columns) + 2).min(room), rows.of(text.rows))
        }
        FloatPlace::CompletionPlace { rows } => (
            float_columns(text.columns, (WIDE_HUNDREDTHS, 100), LIST_COLUMNS),
            rows.max(1),
        ),
    };
    let side = match place {
        FloatPlace::CompletionPlace { .. } => usize::from(columns >= 5),
        _ => usize::from(columns >= 3),
    };
    let room = text.rows.saturating_sub(2 * BUFFER_FLOAT_EDGE_ROWS);
    let room = if room == 0 { text.rows } else { room };
    // A row of padding above its text and one below hold its title and keys on its edges
    // (ADR 0315), given up first where the anchor is short.
    let text_rows = wanted_rows.min(room);
    let padded = text_rows + 2 <= room;
    let rows = text_rows + 2 * usize::from(padded);
    let free = text.rows - rows;
    let above = match place {
        FloatPlace::Top { .. } => free.min(BUFFER_FLOAT_EDGE_ROWS),
        FloatPlace::Bottom { .. } => free - free.min(BUFFER_FLOAT_EDGE_ROWS),
        FloatPlace::Centred { .. } | FloatPlace::CompletionPlace { .. } => free / 2,
    };
    let outer = CellRect {
        row: text.row + above,
        column: text.column + (text.columns - columns) / 2,
        rows,
        columns,
    };
    let inner = CellRect {
        row: outer.row + usize::from(padded),
        column: outer.column + side,
        rows: text_rows,
        columns: columns - 2 * side,
    };
    let none = CellRect {
        rows: 0,
        columns: 0,
        ..inner
    };
    FloatRegions {
        outer,
        inner,
        gap: false,
        candidates: none,
        preview: none,
        shift: 0,
    }
}

/// The row a float at point is placed at (ADR 0246): its pixels from the top of the area it
/// goes in, the top negative where the area's top cuts it, and the cell column it starts at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Anchor {
    pub(crate) top: i64,
    pub(crate) height: u32,
    pub(crate) column: usize,
}

/// Where a float at point goes in `area`, a window's text area (ADR 0138: the completion popup,
/// step 9, and hover, step 10): `rows` rows and `columns` columns of text, with a column of
/// padding on each side, its text's left edge at `anchor`'s column, moved left as far as `area`
/// needs. It goes below the anchor's row, or above it when fewer rows fit below than above,
/// and never covers that row; rows and columns are cut to the room. `None` when nothing fits,
/// or the anchor is outside `area`. `candidates` and `preview` are empty.
///
/// Its rows are cells `cell` pixels tall, as many as fit between the row's edge and the area's,
/// and it is [shifted](FloatRegions::shift) to sit on that edge, off the grid where the row is
/// (ADR 0246).
pub(crate) fn at_px(
    area: CellRect,
    (anchor, cell): (Anchor, u32),
    (rows, columns): (usize, usize),
) -> Option<FloatRegions> {
    let cell = i64::from(cell.max(1));
    let (top, bottom) = (anchor.top, anchor.top + i64::from(anchor.height));
    let area_px = area.rows as i64 * cell;
    let inside = anchor.column >= area.column && anchor.column < area.column + area.columns;
    if !inside || bottom <= 0 || top >= area_px {
        return None;
    }
    let fit = |px: i64| usize::try_from(px.max(0) / cell).unwrap_or(0);
    let (below, above) = (fit(area_px - bottom), fit(top));
    let (row, rows, shift) = if below >= rows || below >= above {
        (bottom / cell, rows.min(below), bottom % cell)
    } else {
        let rows = rows.min(above);
        let end = (top + cell - 1) / cell;
        (end - rows as i64, rows, top - end * cell)
    };
    // The text and a column of padding on each side, as wide as the area lets it be.
    let width = (columns + 2).min(area.columns);
    if rows == 0 || width < 3 {
        return None;
    }
    let column = anchor
        .column
        .saturating_sub(1)
        .min(area.column + area.columns - width)
        .max(area.column);
    let outer = CellRect {
        row: area.row + usize::try_from(row).ok()?,
        column,
        rows,
        columns: width,
    };
    let inner = CellRect {
        column: column + 1,
        columns: width - 2,
        ..outer
    };
    let none = CellRect {
        rows: 0,
        columns: 0,
        ..inner
    };
    Some(FloatRegions {
        outer,
        inner,
        gap: false,
        candidates: none,
        preview: none,
        shift: i32::try_from(shift).ok()?,
    })
}

/// [`at_px`] for an anchor on the cell row `anchor_row` of the frame, as rows of one cell's
/// height place it.
#[cfg(test)]
pub(crate) fn at_point(
    area: CellRect,
    (anchor_row, anchor_column): (usize, usize),
    size: (usize, usize),
) -> Option<FloatRegions> {
    let anchor = Anchor {
        top: anchor_row as i64 - area.row as i64,
        height: 1,
        column: anchor_column,
    };
    at_px(area, (anchor, 1), size)
}

/// The columns of a float that takes `share` of `total` of its anchor's `columns`, at least
/// `least`, and never closer than [`FLOAT_EDGE`] to an edge.
fn float_columns(columns: usize, (share, total): (usize, usize), least: usize) -> usize {
    let room = columns.saturating_sub(2 * FLOAT_EDGE);
    if room == 0 {
        columns
    } else {
        (columns * share / total).max(least).min(room)
    }
}

/// The columns of padding on each side of what a float of `columns` shows.
fn float_side(columns: usize) -> usize {
    if columns >= 12 {
        FLOAT_SIDE
    } else {
        usize::from(columns >= 5)
    }
}

/// [`float_regions`]: the label's rows, the gap, the answer and its padding, for an answer of
/// `extra` rows more than one.
fn answer_regions(
    area: CellRect,
    rows: usize,
    (extra, low): (usize, bool),
    keys: bool,
) -> FloatRegions {
    let text = area;
    // An anchor with no room for both edges is the float's whole.
    let columns = match text.columns.saturating_sub(2 * FLOAT_EDGE) {
        0 => text.columns,
        room => ASK_COLUMNS.min(room),
    };
    let side = float_side(columns);
    let rows = rows.max(1);
    let below = usize::from(text.rows >= rows + 3) + usize::from(keys && text.rows >= rows + 4);
    let gap = text.rows >= rows + 2;
    // With one row, or none, the label and the answer share what there is.
    let content = if text.rows <= 1 {
        text.rows
    } else {
        (rows + usize::from(gap) + 1).min(text.rows)
    };
    let height = content + below;
    // Its top on a completion's float's, with a row of padding above the label, or higher
    // where the rows below would not hold it, its answer grown included (ADR 0241). On the top
    // row it hangs from the edge, and the margin above pads it (ADR 0075).
    let bottom = text.row + text.rows;
    // Low, its bottom a row above the anchor's, as a buffer float's at the bottom.
    let wanted = if low {
        bottom.saturating_sub(height + 1 + BUFFER_FLOAT_EDGE_ROWS)
    } else {
        list_top(text)
    };
    let padded = wanted.min(bottom.saturating_sub(height + extra + 1));
    let (top, first) = if padded > text.row {
        (padded, padded + 1)
    } else {
        (text.row, text.row)
    };
    let outer = CellRect {
        row: top,
        column: text.column + (text.columns - columns) / 2,
        rows: height + (first - top),
        columns,
    };
    let inner = CellRect {
        row: first,
        column: outer.column + side,
        rows: content,
        columns: columns - 2 * side,
    };
    FloatRegions {
        outer,
        inner,
        gap,
        candidates: CellRect {
            rows: 0,
            columns: 0,
            ..inner
        },
        preview: CellRect {
            rows: 0,
            columns: 0,
            ..inner
        },
        shift: 0,
    }
}

#[cfg(test)]
mod tests;
