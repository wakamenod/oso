//! Where a list's float goes in its anchor (ADR 0076, ADR 0315): a completion's, its candidates
//! with or without a preview beside them, and a date prompt's. Its top is where every float that
//! opens where completion does has its own ([`list_top`]).
//!
//! Must not depend on: `editor`, `command`, or any GPU or window-system type.

use super::{
    CellRect, FloatRegions, LIST_COLUMNS, MIN_LIST_COLUMNS, WIDE_HUNDREDTHS, float_columns,
};

/// The fewest and the most columns a completion's float takes, while its anchor allows (ADR 0076,
/// "Smaller and higher, as amended").
const COMPLETION_COLUMNS: (usize, usize) = (72, 96);

/// How wide a list's float is: its share of its anchor's columns, in hundredths, and the fewest
/// and the most it takes while the anchor has them.
#[derive(Clone, Copy, Debug)]
struct Width {
    hundredths: usize,
    least: usize,
    most: usize,
}

/// A date's: its calendar is of one size.
const DATE_WIDTH: Width = Width {
    hundredths: 44,
    least: LIST_COLUMNS,
    most: COMPLETION_COLUMNS.1,
};

/// A completion's (ADR 0076, "Smaller and higher, as amended").
const COMPLETION_WIDTH: Width = Width {
    hundredths: 44,
    least: COMPLETION_COLUMNS.0,
    most: COMPLETION_COLUMNS.1,
};

/// A completion's whose candidates have a preview beside them: they get two fifths of it, too few
/// for long names in less.
const PREVIEWED_WIDTH: Width = Width {
    hundredths: WIDE_HUNDREDTHS,
    least: COMPLETION_COLUMNS.1,
    most: usize::MAX,
};

/// A list's top is this part of its anchor's rows down it.
const TOP_PART: usize = 7;

/// Where a float with the answer's row and `rows` rows right below it goes, centered in `area`,
/// its anchor, its top at [`list_top`] (ADR 0076, ADR 0097, ADR 0112, ADR 0315), as tall whatever
/// they hold, as a date prompt's calendar is. It takes 44% of the columns, from [`LIST_COLUMNS`] to
/// 96, and never comes closer than 2 to an edge, with a column of padding at each side. A small
/// anchor gives up rows. It is never taller than the anchor.
pub(crate) fn list_regions(area: CellRect, rows: usize) -> FloatRegions {
    fitted_regions(area, (rows, rows), DATE_WIDTH, false)
}

/// Where a completion's float goes: [`list_regions`] in [`COMPLETION_COLUMNS`], or in 62% and at
/// least 96 columns if it `previews` beside its candidates, and as tall as what it holds (ADR 0076,
/// as amended). Its top is where a float of `most` rows has
/// it, so that neither it nor the answer's row ever moves, and it has `wanted` rows of
/// candidates, up to as many as that float would have.
pub(crate) fn completion_regions(
    area: CellRect,
    (most, wanted): (usize, usize),
    previews: bool,
) -> FloatRegions {
    let width = if previews {
        PREVIEWED_WIDTH
    } else {
        COMPLETION_WIDTH
    };
    fitted_regions(area, (most, wanted), width, previews)
}

fn fitted_regions(
    text: CellRect,
    (most, wanted): (usize, usize),
    width: Width,
    previews: bool,
) -> FloatRegions {
    let share = (width.hundredths, 100);
    let columns = float_columns(text.columns, share, width.least).min(width.most);
    let side = usize::from(columns >= 5);
    let (row, room, ends) = completion_rows(text, most);
    let shown = wanted.min(room);
    // A shorter list leaves room for the keys' row where the full one had none.
    let ends = if ends == Ends::None && shown < room {
        Ends::Keys
    } else {
        ends
    };
    let rows = (1 + shown + ends.rows()).min(text.rows);
    let above = usize::from(ends == Ends::Room);
    let outer = CellRect {
        row,
        column: text.column + (text.columns - columns) / 2,
        rows,
        columns,
    };
    let inner = CellRect {
        row: outer.row + above,
        rows: usize::from(rows > 0),
        column: outer.column + side,
        columns: columns - 2 * side,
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
        shift: 0,
    }
}

/// The rows a completion's float keeps besides its answer's and its candidates' (ADR 0299, as
/// amended).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Ends {
    None,
    /// Its keys' row alone, below them.
    Keys,
    /// Its keys' row, and a row above and one below, which hold the few points of room around what
    /// it shows.
    Room,
}

impl Ends {
    fn rows(self) -> usize {
        match self {
            Self::None => 0,
            Self::Keys => 1,
            Self::Room => ROOM_ROWS,
        }
    }
}

/// The rows a completion's float with room takes besides its answer's and its candidates'.
pub(crate) const ROOM_ROWS: usize = 3;

/// The row a completion's float with `candidates` rows below its answer starts on in the tiled
/// area `text`, the candidates' rows it has, and what it keeps around them (ADR 0315): a seventh of
/// the area's rows down it, higher as far as its rows need where the area is short. There the room is
/// given up first, then the keys' row, then the candidates.
pub(super) fn completion_rows(text: CellRect, candidates: usize) -> (usize, usize, Ends) {
    let shown = candidates.min(text.rows.saturating_sub(1));
    let ends = match text.rows.saturating_sub(1 + shown) {
        _ if shown == 0 => Ends::None,
        0 => Ends::None,
        1 | 2 => Ends::Keys,
        _ => Ends::Room,
    };
    let rows = (1 + shown + ends.rows()).min(text.rows);
    // On the first row until it has its room, so that a prompt hangs from the edge up to there.
    let top = match ends {
        Ends::Room => (text.rows / TOP_PART).min(text.rows - rows),
        Ends::Keys | Ends::None => 0,
    };
    (text.row + top, shown, ends)
}

/// The row a completion's float starts on in `area`, its anchor, whatever it holds, and so every
/// float that opens where it does: a prompt's and the key list's (ADR 0241, ADR 0315).
pub fn list_top(area: CellRect) -> usize {
    completion_rows(area, crate::complete::ROWS).0
}
