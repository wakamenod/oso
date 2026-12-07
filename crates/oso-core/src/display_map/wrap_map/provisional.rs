//! Provisional rows (ADR 0100, ADR 0103): each logical line one row, unwrapped, found from the
//! display map with no rule read, where an edit spent its budget or a new width waits for a job.
//! A line's last row carries the rows of the block below it, so that they count at once
//! (ADR 0250).
//!
//! Must not depend on: windows, the renderer or the rules of `breaks.rs`.

use super::Row;
use super::edit::Fresh;
use super::stream::below;
use crate::display_map::{DisplayPoint, DisplaySnapshot};
use crate::sum_tree::Bias;

/// The most bytes [`provisional`] searches for line breaks; past it, it finds the lines from
/// the display map, in O(log n), so that a long provisional row costs no more than a short one.
const SEARCHED: usize = 4 * 1024;

/// Provisional rows over `range` of `display`, a row's start to an old row's: each logical
/// line one row, unwrapped, and the empty line after a last line break if the range reaches
/// it, each line's last row with the rows of the block below it (ADR 0250). A short range with
/// no line break but at its end, as a spent splice's within a long line, takes one search of
/// its bytes and no scan.
pub(super) fn provisional(
    display: &DisplaySnapshot,
    range: (usize, usize),
    fresh: &mut Vec<Fresh>,
) {
    let (at, end) = range;
    if at < end {
        let single = end - at <= SEARCHED && {
            let mut breaks = 0;
            let mut last = 0;
            let mut offset = at;
            for piece in display.text_in(at..end) {
                for (index, _) in piece.match_indices('\n') {
                    breaks += 1;
                    last = offset + index;
                }
                offset += piece.len();
            }
            breaks == 0 || (breaks == 1 && last + 1 == end)
        };
        if single {
            let ends_line =
                end == display.len() || display.offset_to_display_point(end).column == 0;
            let below = match ends_line {
                true => below(display, display.offset_to_display_point(at).row, end),
                false => 0,
            };
            fresh.push(provisional_row(end - at, !ends_line, below));
        } else {
            lines_between(display, (at, end), fresh);
        }
    }
    let point = display.max_point();
    if end == display.len() && point.row > 0 && point.column == 0 {
        // The empty line after a last line break, which no byte holds.
        let below = below(display, point.row, end);
        fresh.push(provisional_row(0, false, below));
    }
}

/// A provisional row `len` bytes long, whose line goes on past it if it `continues`, with the
/// rows of the block `below` it.
fn provisional_row(len: usize, continues: bool, below: u8) -> Fresh {
    Fresh::Row(Row {
        len: u32::try_from(len).unwrap_or(u32::MAX),
        continues,
        // Unknown, so a later resync here compares columns.
        tabs: true,
        back: 0,
        below,
    })
}

/// [`provisional`]'s rows for a long range: its first line's part, its whole lines, and its
/// last line's part, each found from the display map.
fn lines_between(display: &DisplaySnapshot, (at, end): (usize, usize), fresh: &mut Vec<Fresh>) {
    let len = display.len();
    let first = display.offset_to_display_point(at).row;
    let first_end = super::line_end(display, first, len);
    if end <= first_end {
        let below = match end == first_end {
            true => below(display, first, end),
            false => 0,
        };
        fresh.push(provisional_row(end - at, end < first_end, below));
        return;
    }
    fresh.push(provisional_row(
        first_end - at,
        false,
        below(display, first, first_end),
    ));
    let last = display.offset_to_display_point(end).row;
    let last_start = display.display_point_to_offset(DisplayPoint::new(last, 0), Bias::Left);
    whole_lines(display, (first + 1, first_end), (last, last_start), fresh);
    if end > last_start {
        let last_end = super::line_end(display, last, len);
        let below = match end == last_end {
            true => below(display, last, end),
            false => 0,
        };
        fresh.push(provisional_row(end - last_start, end < last_end, below));
    }
}

/// The whole lines from `line`, which starts at `start`, to `last`, which starts at `end`, as
/// runs of lines, and each with a block below it as a row of its own (ADR 0250): a search of
/// the blocks there, O(log n) each.
fn whole_lines(
    display: &DisplaySnapshot,
    (mut line, mut start): (usize, usize),
    (last, end): (usize, usize),
    fresh: &mut Vec<Fresh>,
) {
    let len = display.len();
    let run = |fresh: &mut Vec<Fresh>, (from, at): (usize, usize), to: (usize, usize)| {
        if to.0 > from {
            fresh.push(Fresh::Lines(
                u32::try_from(to.0 - from).unwrap_or(u32::MAX),
                to.1 - at,
            ));
        }
    };
    let anchors: Vec<usize> = display
        .blocks_from(start)
        .map(|block| block.anchor)
        .take_while(|&anchor| anchor < end)
        .collect();
    for anchor in anchors {
        let held = display.offset_to_display_point(anchor).row;
        if held < line || held >= last {
            continue;
        }
        let held_start = display.display_point_to_offset(DisplayPoint::new(held, 0), Bias::Left);
        let held_end = super::line_end(display, held, len);
        let rows = below(display, held, held_end);
        if rows == 0 {
            // Hidden by a fold, or not at its line's end.
            continue;
        }
        run(fresh, (line, start), (held, held_start));
        fresh.push(provisional_row(held_end - held_start, false, rows));
        (line, start) = (held + 1, held_end);
    }
    run(fresh, (line, start), (last, end));
}
