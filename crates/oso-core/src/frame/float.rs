//! Where a float goes over the frame: a prompt's panel at the top of the tiled window and a
//! completion's list centred in it, both on the window's gutter and text together, so that line
//! numbers never move one (ADR 0072, ADR 0075, ADR 0076, ADR 0097); a float at point under
//! or over the cursor's row, in the window's text area (ADR 0138); and a float that shows a
//! buffer, at a place its owner gives (ADR 0193).
//!
//! Must not depend on: `editor`, `command`, or any GPU or window-system type.

use super::{CellRect, FrameLayout};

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
}

/// The share of the frame's columns a float takes, in tenths, before its bounds.
const FLOAT_TENTHS: usize = 6;

/// The fewest columns a float takes, while the frame allows.
const FLOAT_MIN_COLUMNS: usize = 40;

/// The columns a float keeps from each edge of the frame.
const FLOAT_EDGE: usize = 2;

/// The columns of padding on each side of what a float shows, while it is wide enough.
const FLOAT_SIDE: usize = 2;

/// Where a float with `rows` rows of label goes, attached to the top edge of the tiled area in
/// `frame` and centered on it, as the minibuffer does, whatever the windows' layout
/// (ADR 0026, ADR 0075, ADR 0097, ADR 0112). It takes 60% of those columns, at least 40, and never
/// comes closer than 2 to an edge. Below the
/// label come a row of padding, the answer's row and a row of padding, with 2 columns of
/// padding on each side. A small frame gives up the padding below first, then the gap, then
/// the label's rows; with one row of text left, the label and the answer share it. It is
/// never taller than the tiled area, so the bottom modelines and the echo area stay in view.
pub fn float_regions(frame: &FrameLayout, rows: usize) -> FloatRegions {
    answer_regions(frame, rows)
}

/// The share of the frame's columns a completion's float takes, in hundredths.
const COMPLETION_HUNDREDTHS: usize = 62;

/// Where a completion's float goes, centered in the tiled area in `frame`
/// (ADR 0076, ADR 0097, ADR 0112): the answer's row and `candidates` rows right below it, with no padding rows, as tall
/// whatever matches. It takes 62% of the columns, at least 40, and never comes closer than 2 to
/// an edge, with a column of padding at each side. A small frame gives up candidate rows. It is
/// never taller than the tiled area.
pub(crate) fn completion_regions(
    frame: &FrameLayout,
    candidates: usize,
    previews: bool,
) -> FloatRegions {
    let text = frame.tiled();
    let columns = float_columns(text.columns, COMPLETION_HUNDREDTHS, 100);
    let side = usize::from(columns >= 5);
    let shown = candidates.min(text.rows.saturating_sub(1));
    let rows = (1 + shown).min(text.rows);
    let outer = CellRect {
        row: text.row + (text.rows - rows) / 2,
        column: text.column + (text.columns - columns) / 2,
        rows,
        columns,
    };
    let inner = CellRect {
        rows: usize::from(rows > 0),
        column: outer.column + side,
        columns: columns - 2 * side,
        ..outer
    };
    let mut candidates = CellRect {
        row: inner.row + 1,
        rows: shown,
        ..inner
    };
    let mut preview = CellRect {
        rows: 0,
        columns: 0,
        ..candidates
    };
    // The list takes 2/5, a column divides, and the preview takes the rest.
    let list = inner.columns * 2 / 5;
    if previews && shown > 0 && list >= MIN_LIST_COLUMNS && inner.columns > list + 1 {
        candidates.columns = list;
        preview = CellRect {
            column: inner.column + list + 1,
            columns: inner.columns - list - 1,
            ..candidates
        };
    }
    FloatRegions {
        outer,
        inner,
        gap: false,
        candidates,
        preview,
    }
}

/// A share of the tiled area, in hundredths: at most 100 (ADR 0193).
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
/// of the tiled area's, but at least `least`, as the floating terminal's 100 columns are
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
    /// Centred on the tiled area, with columns and rows of text each a cap and a share.
    Centred { columns: Bound, rows: Bound },
    /// At a completion's float's centre and as wide (ADR 0076), with `rows` rows of text.
    CompletionPlace { rows: usize },
    /// Centred across the tiled area and at its top, as [`FloatPlace::Centred`] is sized
    /// (ADR 0202).
    Top { columns: Bound, rows: Bound },
    /// Centred across the tiled area and at its bottom, as [`FloatPlace::Centred`] is sized
    /// (ADR 0202).
    Bottom { columns: Bound, rows: Bound },
}

/// The rows a buffer float keeps from the top and the bottom of the tiled area.
const BUFFER_FLOAT_EDGE_ROWS: usize = 1;

/// Where a buffer float at `place` goes over the tiled area in `frame` (ADR 0193): its text
/// with a column of padding at each side, as a completion's float has, and no padding rows.
/// It never comes closer than 2 columns or 1 row to an edge, nor is it taller than the tiled
/// area; a small frame gives up rows first. At the top or the bottom (ADR 0202), it keeps that
/// one row from its edge. `candidates` and `preview` are empty.
pub(crate) fn buffer_float_regions(frame: &FrameLayout, place: FloatPlace) -> FloatRegions {
    let text = frame.tiled();
    let (columns, wanted_rows) = match place {
        FloatPlace::Centred { columns, rows }
        | FloatPlace::Top { columns, rows }
        | FloatPlace::Bottom { columns, rows } => {
            let room = text.columns.saturating_sub(2 * FLOAT_EDGE);
            let room = if room == 0 { text.columns } else { room };
            ((columns.of(text.columns) + 2).min(room), rows.of(text.rows))
        }
        FloatPlace::CompletionPlace { rows } => (
            float_columns(text.columns, COMPLETION_HUNDREDTHS, 100),
            rows.max(1),
        ),
    };
    let side = match place {
        FloatPlace::CompletionPlace { .. } => usize::from(columns >= 5),
        _ => usize::from(columns >= 3),
    };
    let room = text.rows.saturating_sub(2 * BUFFER_FLOAT_EDGE_ROWS);
    let room = if room == 0 { text.rows } else { room };
    let rows = wanted_rows.min(room);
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
        column: outer.column + side,
        columns: columns - 2 * side,
        ..outer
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
    }
}

/// Where a float at point goes in `area`, a window's text area (ADR 0138: the completion popup,
/// step 9, and hover, step 10): `rows` rows and `columns` columns of text, with a column of
/// padding on each side, its text's left edge at `anchor`'s column, moved left as far as `area`
/// needs. It goes below the anchor's row, or above it when fewer rows fit below than above,
/// and never covers that row; rows and columns are cut to the room. `None` when nothing fits,
/// or the anchor is outside `area`. `candidates` and `preview` are empty.
pub(crate) fn at_point(
    area: CellRect,
    (anchor_row, anchor_column): (usize, usize),
    (rows, columns): (usize, usize),
) -> Option<FloatRegions> {
    let inside = |at: usize, start: usize, len: usize| at >= start && at < start + len;
    if !inside(anchor_row, area.row, area.rows) || !inside(anchor_column, area.column, area.columns)
    {
        return None;
    }
    let below = area.row + area.rows - (anchor_row + 1);
    let above = anchor_row - area.row;
    let (row, rows) = if below >= rows || below >= above {
        (anchor_row + 1, rows.min(below))
    } else {
        let rows = rows.min(above);
        (anchor_row - rows, rows)
    };
    // The text and a column of padding on each side, as wide as the area lets it be.
    let width = (columns + 2).min(area.columns);
    if rows == 0 || width < 3 {
        return None;
    }
    let column = anchor_column
        .saturating_sub(1)
        .min(area.column + area.columns - width)
        .max(area.column);
    let outer = CellRect {
        row,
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
    })
}

/// The columns of a float that takes `share` of `total` of the text area's `columns`, at least
/// 40, and never closer than 2 to an edge.
fn float_columns(columns: usize, share: usize, total: usize) -> usize {
    let room = columns.saturating_sub(2 * FLOAT_EDGE);
    if room == 0 {
        columns
    } else {
        (columns * share / total).max(FLOAT_MIN_COLUMNS).min(room)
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

/// [`float_regions`]: the label's rows, the gap, the answer and its padding.
fn answer_regions(frame: &FrameLayout, rows: usize) -> FloatRegions {
    let text = frame.tiled();
    let columns = float_columns(text.columns, FLOAT_TENTHS, 10);
    let side = float_side(columns);
    let rows = rows.max(1);
    let below = text.rows >= rows + 3;
    let gap = text.rows >= rows + 2;
    // With one row, or none, the label and the answer share what there is.
    let content = if text.rows <= 1 {
        text.rows
    } else {
        (rows + usize::from(gap) + 1).min(text.rows)
    };
    let outer = CellRect {
        row: text.row,
        column: text.column + (text.columns - columns) / 2,
        rows: content + usize::from(below),
        columns,
    };
    let inner = CellRect {
        column: outer.column + side,
        rows: content,
        columns: columns - 2 * side,
        ..outer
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
    }
}

#[cfg(test)]
mod tests;
