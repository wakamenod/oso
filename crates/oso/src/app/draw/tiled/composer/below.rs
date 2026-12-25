//! The mark of a native transcript scrolled away from its end (ADR 0308, as amended): a small
//! round float with an arrow down, centred over the composer on the row above its float. A click
//! on it scrolls the window to its end, as the wheel does, and the window follows the end again.
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state, and what
//! the frames keep of the marks.
//!
//! - It shows in every window on a native transcript whose rows below its view, or under its
//!   composer's float, are not all blank: never while the window follows the end, as the rows
//!   kept under the last are blank.
//! - It stands on the row above the composer's float, or above the request's line there (ADR 0353),
//!   where the float is over the window, centred over it, else on the window's last text row, centred over the text's width; left of a hidden
//!   composer's pill there that it would touch. It says no words: what the session does while
//!   text has that row, the header says (ADR 0327).
//! - It is drawn in the done sessions' face while the transcript grew since the window left its
//!   end, which the frames keep ([`Seen`]).
//! - Its arrow is drawn as an image as high as its row, or as `↓` with `[ui] marks = "text"`.
//! - It is a float, so the agent's picture paints it over as it paints every float.

use oso_core::buffer::BufferId;
use oso_core::editor::Editor;
use oso_core::frame::CellRect;
use oso_core::window::{DockSlot, WindowId};
use oso_render::{
    Bands, Face, FloatFill, Layer, Lift, MarkedLines, Pane, PaneContent, PaneId, PaneRows, Panel,
    Rules, Span,
};

use super::covered_from;
use super::pill::{PILL_PANES, Pill};
use crate::app::sessions::NativeSessions;

/// The first id of the marks' panes, two each: as many marks as windows on transcripts, so not
/// a window's.
pub(in crate::app::draw) const BELOW_PANES: u32 = PILL_PANES + (1 << 28);
/// The cells the mark takes across: its arrow's two, as high as they are wide, and one at each
/// side, with which its corners make it round.
const COLUMNS: usize = 4;
/// The arrow with the space it spills into (ADR 0231).
const ARROW: &str = "↓ ";
/// The span of a mark's line that begins with its arrow: its row and its index.
const ARROW_AT: &[(usize, usize)] = &[(0, 0)];

/// What the frames keep of the marks: for each window that shows one, how long its transcript
/// was when the window left its end.
pub(in crate::app::draw) type Seen = Vec<(WindowId, usize)>;

/// A window's mark: the window, its cells, the rows below its view, the text it is over and its
/// arrow's face.
#[derive(Debug)]
pub(in crate::app::draw) struct Below {
    pub(in crate::app::draw) window: WindowId,
    pub(in crate::app::draw) cells: CellRect,
    pub(in crate::app::draw) rows: usize,
    room: CellRect,
    /// Where its grid's cell `(0, 0)` is under cards: its window's (ADR 0298, ADR 0315).
    origin: [u32; 2],
    face: Face,
}

/// The marks of the frame's windows on native transcripts, beside `pills`. `seen` is what the
/// frames keep, brought up to date: a window that leaves its end is noted with its transcript's
/// length, and one that shows no mark is forgotten.
pub(in crate::app::draw) fn marks(editor: &Editor, pills: &[Pill], seen: &mut Seen) -> Vec<Below> {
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
        if let Some(mark) = mark(editor, id, (rows, length > left), pills) {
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
    let seen = area.rows.saturating_sub(covered(editor, host, id, area));
    let rows = editor.rows_past(id, seen);
    (rows > 0).then(|| (rows, buffer.text().len()))
}

/// The rows at the bottom of the text `area` of the window `id`, on `host`, that its composer's
/// float covers, and a request's line above it.
fn covered(editor: &Editor, host: BufferId, id: WindowId, area: CellRect) -> usize {
    float_over(editor, host, id).map_or(0, |(top, _)| (area.row + area.rows).saturating_sub(top))
}

/// The cells of `host`'s composer's float, while it floats over the window `id`, and the first row that
/// it or a request's line above it covers.
fn float_over(editor: &Editor, host: BufferId, id: WindowId) -> Option<(usize, CellRect)> {
    if editor.dock_carrier(host) != Some(id) {
        return None;
    }
    let composer = editor.dock_window(host, DockSlot::Composer)?;
    let float = editor.frame().floated(composer)?;
    Some((covered_from(editor, host)?, float))
}

/// The mark of the window `id`, `rows` below its view and `grown` since it left its end, beside
/// `pills`; none where it does not fit.
fn mark(
    editor: &Editor,
    id: WindowId,
    (rows, grown): (usize, bool),
    pills: &[Pill],
) -> Option<Below> {
    let host = editor.window_by_id(id)?.buffer();
    let area = Some(editor.regions(id)?.text).filter(|area| area.rows > 0)?;
    // Centred over the composer, or where it would be: as wide as the text and its wrap's mark.
    let (row, over) = match float_over(editor, host, id) {
        Some((top, float)) => (
            top.checked_sub(1).filter(|&row| row >= area.row)?,
            (float.column, float.columns),
        ),
        None => {
            let most = editor
                .session_text_width()
                .map_or(usize::MAX, |most| most + 1);
            (
                area.row + area.rows - 1,
                (area.column, area.columns.min(most)),
            )
        }
    };
    let centred = over.0 + over.1.checked_sub(COLUMNS)? / 2;
    // Left of a pill on its row that it would touch, with two cells between: each one's shadow
    // reaches a cell past it, and panes in one layer must not overlap.
    let column = (pills.iter())
        .find(|pill| pill.host == host && pill.cells.row == row)
        .map_or(Some(centred), |pill| {
            let most = pill.cells.column.checked_sub(COLUMNS + 2)?;
            Some(centred.min(most)).filter(|&column| column > area.column)
        })?;
    Some(Below {
        window: id,
        cells: CellRect {
            row,
            column,
            rows: 1,
            columns: COLUMNS,
        },
        rows,
        room: area,
        origin: editor.frame().origin_at(area.row, area.column),
        face: match grown {
            true => Face::SessionDone,
            false => Face::Float,
        },
    })
}

/// The span of each of `marks`.
pub(in crate::app::draw) fn spans(marks: &[Below]) -> Vec<[Span<'static>; 1]> {
    (marks.iter())
        .map(|mark| {
            [Span {
                text: ARROW,
                face: mark.face,
            }]
        })
        .collect()
}

/// The line of each of `marks`, as `spans` has them.
pub(in crate::app::draw) fn lines<'a>(spans: &'a [[Span<'a>; 1]]) -> Vec<[&'a [Span<'a>]; 1]> {
    spans.iter().map(|spans| [&spans[..]]).collect()
}

/// Pushes each of `marks`' panel and arrow, `lines` their lines, onto `list`, the arrow as its
/// character if `as_text`: floats, over every tiled pane and under the floats that are about the
/// person's keys.
pub(in crate::app::draw) fn panes<'a>(
    marks: &[Below],
    lines: &'a [[&'a [Span<'a>]; 1]],
    as_text: bool,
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
                inside: oso_render::Inside::NONE,
            }),
            bands: Bands::NONE,
            rules: Rules::NONE,
            rows: PaneRows::Grid,
            content: PaneContent::Lines(&[]),
            dim: 0.0,
            lift: Lift::NONE,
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
            content: PaneContent::MarkedLines(MarkedLines {
                lines: line,
                marks: if as_text { &[] } else { ARROW_AT },
            }),
            dim: 0.0,
            lift: Lift::NONE,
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
    (marks(editor, &pills, &mut Seen::new()).into_iter())
        .find(|mark| {
            let cells = mark.cells;
            (cells.row..cells.row + cells.rows).contains(&row)
                && (cells.column..cells.column + cells.columns).contains(&column)
        })
        .map(|mark| (mark.window, mark.rows))
}

#[cfg(test)]
mod tests;
