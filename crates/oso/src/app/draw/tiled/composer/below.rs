//! The mark of a native transcript scrolled away from its end (ADR 0308, as amended): a one-row
//! float at the right of the transcript's text, on the row above the composer's float, saying
//! how many rows lie below the view and the key that goes to the end. A click on it scrolls the
//! window to its end, as the wheel does, and the window follows the end again.
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state, and what
//! the frames keep of the marks.
//!
//! - It shows in every window on a native transcript whose rows below its view, or under its
//!   composer's float, are not all blank: never while the window follows the end, as the rows
//!   kept under the last are blank.
//! - It stands on the row above the composer's float where the float is over the window, else
//!   on the window's last text row, at the right; left of a hidden composer's pill on that row.
//! - It is drawn in the done sessions' face while the transcript grew since the window left its
//!   end, which the frames keep ([`Seen`]).
//! - Above a composer's float, where the row would say what the session does (`doing`), it says
//!   that first, short: `⠹ 1m 32s · ↓ 37 rows · M->` (ADR 0327).
//! - Narrow, the key drops first, then what the session does, then the word `rows`, then the count.
//! - It is a float, so the agent's picture paints it over as it paints every float.

use std::ops::Range;

use oso_core::buffer::BufferId;
use oso_core::editor::Editor;
use oso_core::frame::CellRect;
use oso_core::minibuffer::cells_of;
use oso_core::window::{DockSlot, WindowId};
use oso_render::{
    Bands, Face, FloatFill, Layer, Pane, PaneContent, PaneId, PaneRows, Panel, Rules, Span,
};

use super::doing::face as doing_face;
use super::pill::{PILL_PANES, Pill};
use crate::app::sessions::NativeSessions;
use crate::sessions::native::doing::Piece;

/// What stands between the count and the key.
const BETWEEN: &str = " · ";
/// The most runs a mark has: three of what the session does, the count, the key, and what is
/// between.
const MOST: usize = 7;
/// The first id of the marks' panes, two each: as many marks as windows on transcripts, so not
/// a window's.
pub(in crate::app::draw) const BELOW_PANES: u32 = PILL_PANES + (1 << 28);

/// What the frames keep of the marks: for each window that shows one, how long its transcript
/// was when the window left its end.
pub(in crate::app::draw) type Seen = Vec<(WindowId, usize)>;

/// A window's mark: the window, its cells, the rows below its view, the text it is over, its
/// text and the face of each run of it.
#[derive(Debug)]
pub(in crate::app::draw) struct Below {
    pub(in crate::app::draw) window: WindowId,
    pub(in crate::app::draw) cells: CellRect,
    pub(in crate::app::draw) rows: usize,
    room: CellRect,
    /// Where its grid's cell `(0, 0)` is under cards: its window's (ADR 0298, ADR 0315).
    origin: [u32; 2],
    pub(in crate::app::draw) text: String,
    runs: [(Range<usize>, Face); MOST],
    count: usize,
}

/// The marks of the frame's windows on native transcripts, beside `pills`, naming the key
/// `natives` gives to the end. `seen` is what the frames keep, brought up to date: a window
/// that leaves its end is noted with its transcript's length, and one that shows no mark is
/// forgotten.
pub(in crate::app::draw) fn marks(
    editor: &Editor,
    natives: Option<&NativeSessions>,
    pills: &[Pill],
    seen: &mut Seen,
) -> Vec<Below> {
    let end = natives.and_then(|natives| natives.placeholder()?.end.as_deref());
    let mut marks = Vec::new();
    for &(id, _) in editor.frame().windows() {
        let Some((rows, length)) = rows_below(editor, id) else {
            continue;
        };
        let left = match seen.iter().find(|(window, _)| *window == id) {
            Some(&(_, left)) => left,
            None => {
                seen.push((id, length));
                length
            }
        };
        let doing = (natives.filter(|_| says_doing(editor, id)))
            .and_then(|natives| natives.doing_briefly(editor.window_by_id(id)?.buffer()));
        let said = (doing.as_deref(), end);
        if let Some(mark) = mark(editor, id, (rows, length > left), pills, said) {
            marks.push(mark);
        }
    }
    seen.retain(|(window, _)| marks.iter().any(|mark| mark.window == *window));
    marks
}

/// The rows below the view of the window `id`, if it shows a native transcript and they are
/// not all blank, and the transcript's length.
fn rows_below(editor: &Editor, id: WindowId) -> Option<(usize, usize)> {
    let window = editor.window_by_id(id)?;
    let host = window.buffer();
    let buffer = editor
        .buffer(host)
        .filter(|buffer| buffer.is_native_session())?;
    let area = editor.regions(id)?.text;
    let display = buffer.display();
    let seen = area.rows.saturating_sub(covered(editor, host, id, area));
    let rows = window
        .row_count(&display)
        .saturating_sub(window.top_row(&display) + seen);
    (rows > 0).then(|| (rows, buffer.text().len()))
}

/// The rows at the bottom of the text `area` of the window `id`, on `host`, that its composer's
/// float covers.
fn covered(editor: &Editor, host: BufferId, id: WindowId, area: CellRect) -> usize {
    float_top(editor, host, id).map_or(0, |top| (area.row + area.rows).saturating_sub(top))
}

/// The top row of `host`'s composer's float, while it floats over the window `id`.
fn float_top(editor: &Editor, host: BufferId, id: WindowId) -> Option<usize> {
    if editor.dock_carrier(host) != Some(id) {
        return None;
    }
    let composer = editor.dock_window(host, DockSlot::Composer)?;
    Some(editor.frame().floated(composer)?.row)
}

/// Whether the window `id` has a row above its transcript's composer.
fn says_doing(editor: &Editor, id: WindowId) -> bool {
    (editor.window_by_id(id)).is_some_and(|window| float_top(editor, window.buffer(), id).is_some())
}

/// The mark of the window `id`, `rows` below its view and `grown` since it left its end, beside
/// `pills`, saying first what its session is `doing` and naming `end`, the key to the end; none
/// where it does not fit.
fn mark(
    editor: &Editor,
    id: WindowId,
    (rows, grown): (usize, bool),
    pills: &[Pill],
    (doing, end): (Option<&[Piece]>, Option<&str>),
) -> Option<Below> {
    let host = editor.window_by_id(id)?.buffer();
    let area = Some(editor.regions(id)?.text).filter(|area| area.rows > 0)?;
    let row = match float_top(editor, host, id) {
        Some(top) => top.checked_sub(1).filter(|&row| row >= area.row)?,
        None => area.row + area.rows - 1,
    };
    // Left of a pill on its row, with two cells between: each one's shadow reaches a cell past
    // it, and panes in one layer must not overlap.
    let right = (pills.iter())
        .find(|pill| pill.host == host && pill.cells.row == row)
        .map_or(area.column + area.columns - 1, |pill| pill.cells.column - 2);
    let count = rows.to_string();
    let counted = format!("↓ {count} {}", if rows == 1 { "row" } else { "rows" });
    let short = format!("↓ {count}");
    let tries = [
        (doing, counted.as_str(), end),
        (doing, counted.as_str(), None),
        (None, counted.as_str(), None),
        (None, short.as_str(), None),
        (None, "↓", None),
    ];
    let face = if grown {
        Face::SessionDone
    } else {
        Face::Float
    };
    let (text, runs, count) = (tries.into_iter())
        .map(|(doing, said, key)| texts(doing.unwrap_or_default(), (said, face), key))
        .find(|(text, _, _)| area.column + cells_of(text) + 2 <= right)?;
    let columns = cells_of(&text) + 2;
    let cells = CellRect {
        row,
        column: right - columns,
        rows: 1,
        columns,
    };
    Some(Below {
        window: id,
        cells,
        rows,
        room: area,
        origin: editor.frame().origin_at(area.row, area.column),
        text,
        runs,
        count,
    })
}

/// A mark's text and the faces of its runs: what its session is `doing`, if anything, what it says,
/// in `face`, and `key`, if given.
fn texts(
    doing: &[Piece],
    (said, face): (&str, Face),
    key: Option<&str>,
) -> (String, [(Range<usize>, Face); MOST], usize) {
    let mut runs: [(Range<usize>, Face); MOST] = std::array::from_fn(|_| (0..0, Face::Text));
    let (mut text, mut count) = (String::new(), 0);
    let mut add = |piece: &str, face: Face| {
        let start = text.len();
        text.push_str(piece);
        if let Some(run) = runs.get_mut(count) {
            *run = (start..text.len(), face);
            count += 1;
        }
    };
    for (piece, tone) in doing {
        add(piece, doing_face(*tone));
    }
    if !doing.is_empty() {
        add(BETWEEN, Face::Prompt);
    }
    add(said, face);
    if let Some(key) = key {
        add(BETWEEN, Face::Prompt);
        add(key, Face::Key);
    }
    (text, runs, count)
}

/// The spans of each of `marks`.
pub(in crate::app::draw) fn spans(marks: &[Below]) -> Vec<[Span<'_>; MOST]> {
    (marks.iter())
        .map(|mark| {
            std::array::from_fn(|index| {
                let (range, face) = &mark.runs[index];
                Span {
                    text: if index < mark.count {
                        &mark.text[range.clone()]
                    } else {
                        ""
                    },
                    face: *face,
                }
            })
        })
        .collect()
}

/// The line of each of `marks`, as `spans` has them.
pub(in crate::app::draw) fn lines<'a>(
    marks: &[Below],
    spans: &'a [[Span<'a>; MOST]],
) -> Vec<[&'a [Span<'a>]; 1]> {
    (marks.iter().zip(spans))
        .map(|(mark, spans)| [&spans[..mark.count]])
        .collect()
}

/// Pushes each of `marks`' panel and text, `lines` their lines, onto `list`: floats, over every
/// tiled pane and under the floats that are about the person's keys.
pub(in crate::app::draw) fn panes<'a>(
    marks: &[Below],
    lines: &'a [[&'a [Span<'a>]; 1]],
    list: &mut Vec<Pane<'a>>,
) {
    for (index, (mark, line)) in marks.iter().zip(lines).enumerate() {
        let id = BELOW_PANES + 2 * u32::try_from(index).unwrap_or(0);
        // Its shadow reaches a cell around it, inside its transcript's text.
        let around = CellRect {
            row: mark.cells.row.saturating_sub(1).max(mark.room.row),
            column: mark.cells.column.saturating_sub(1).max(mark.room.column),
            rows: mark.cells.rows + 1,
            columns: mark.cells.columns + 2,
        };
        list.push(Pane {
            id: PaneId(id),
            region: around,
            layer: Layer::FLOAT,
            origin: Some(mark.origin),
            background: None,
            panel: Some(Panel {
                cells: mark.cells,
                field: None,
                field_room: mark.cells,
                keys: &[],
                selected: None,
                marked: None,
                fill: FloatFill::Surface,
                edge: Face::FloatEdge,
                chips: &[],
            }),
            bands: Bands::NONE,
            rules: Rules::NONE,
            rows: PaneRows::Grid,
            content: PaneContent::Lines(&[]),
            dim: 0.0,
        });
        let inner = CellRect {
            column: mark.cells.column + 1,
            columns: mark.cells.columns - 2,
            ..mark.cells
        };
        list.push(Pane {
            id: PaneId(id + 1),
            region: inner,
            layer: Layer::FLOAT_CONTENT,
            origin: Some(mark.origin),
            background: None,
            panel: None,
            bands: Bands::NONE,
            rules: Rules::NONE,
            rows: PaneRows::Grid,
            content: PaneContent::Lines(line),
            dim: 0.0,
        });
    }
}

/// The window whose mark is at `row` and `column`, and the rows below its view, if one is
/// there: a click on it scrolls the window to its end.
pub(in crate::app) fn below_at(
    editor: &Editor,
    natives: Option<&NativeSessions>,
    row: usize,
    column: usize,
) -> Option<(WindowId, usize)> {
    let pills = super::pill::pills(editor, natives);
    (marks(editor, natives, &pills, &mut Seen::new()).into_iter())
        .find(|mark| {
            let cells = mark.cells;
            (cells.row..cells.row + cells.rows).contains(&row)
                && (cells.column..cells.column + cells.columns).contains(&column)
        })
        .map(|mark| (mark.window, mark.rows))
}

#[cfg(test)]
mod tests;
