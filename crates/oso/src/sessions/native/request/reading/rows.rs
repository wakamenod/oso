//! The rows of a request's body that a window shows, from what is laid out of it (ADR 0182,
//! "Reading").
//!
//! Must not depend on: the app or the clock; it reads a screen and the display it was laid out of.

use std::ops::Range;

use oso_core::display_map::DisplaySnapshot;
use oso_core::window::Screen;

use super::Row;

/// Puts the rows of `body`, its bytes in the buffer `display` is of, that `screen` shows in its
/// first `height` rows of cells, `cell` pixels tall each, in `out`, in place of what it held.
///
/// A picture above them is one row of the screen and many cells tall (ADR 0246), so where a row is, is
/// told by its pixels, and not by how many rows are before it. One those cells show in part is not in
/// view, nor is one that is not a cell tall, as no row of a request is. Whether they lie across two rows of
/// cells each, as one whose height is not of whole cells puts them.
///
/// A row's cells are counted to where its text ends, past the window's edge too, and not to what is
/// drawn of it: where the next row of its line starts, or the line ends.
pub fn rows(
    screen: &Screen,
    display: &DisplaySnapshot,
    (height, cell): (usize, u32),
    body: &Range<usize>,
    out: &mut Vec<Row>,
) -> bool {
    out.clear();
    let mut across = false;
    for (index, row) in screen.rows().iter().enumerate() {
        // A block's rows below a line hold no text (ADR 0250).
        if row.block.is_some() || !body.contains(&row.start) {
            continue;
        }
        let Some((top, tall)) = screen.span_px(index..index + 1) else {
            continue;
        };
        let (Ok(top), true) = (usize::try_from(top), tall == cell && cell > 0) else {
            continue;
        };
        let cell = cell as usize;
        if top + cell > height * cell {
            break;
        }
        across |= !top.is_multiple_of(cell);
        let end = if row.continues {
            display.offset_to_display_point(row.end).column
        } else {
            display.row_cells(row.line)
        };
        out.push(Row {
            start: row.start - body.start,
            end: row.end.min(body.end) - body.start,
            at: top / cell,
            cells: end.saturating_sub(screen.origin(row)) + screen.lead(row),
            under: None,
        });
    }
    across
}
