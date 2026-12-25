//! The row above a native session's composer, which says what the session does (ADR 0327, ADR
//! 0304): drawn on the blank row between the transcript's end and the float (ADR 0308), in line
//! with a reply's words.
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.
//!
//! - It is no text of the transcript's, so nothing that reads, searches or copies that meets it,
//!   and it is in the transcript's window, which agents never see.
//! - Where text of the transcript has the row, scrolled up, the row says nothing: the header says
//!   how long a turn runs ([`has_row`]).
//! - Nor while a request's line has it, whose keys are what the session waits for (ADR 0353).
//! - Its words are quiet and not faint: on the current line, in the shadow of the composer's float, faint
//!   text is under 4.5:1 in `light` (a theme's test).

use oso_core::editor::Editor;
use oso_core::frame::CellRect;
use oso_core::window::{DockSlot, WindowId};
use oso_render::{Bands, Face, Lift, Pane, PaneContent, PaneRows, Rules, Span};

use super::{TEXT, covered_from};
use crate::app::draw::tiled::{Part, pane_id};
use crate::app::sessions::NativeSessions;
use crate::sessions::native::doing::{Piece, Tone};

/// The columns of a transcript's text that stand before a reply's words.
const INDENT: usize = 2;

/// A window's row: the window, its cells and its words.
pub(in crate::app::draw) struct Row {
    window: WindowId,
    cells: CellRect,
    words: Vec<Piece>,
}

/// The face of a piece said in `tone`.
fn face(tone: Tone) -> Face {
    match tone {
        Tone::Running => Face::SessionWorking,
        Tone::Quiet => Face::Prompt,
        Tone::Key => Face::Key,
        Tone::Failed => Face::SessionFailed,
    }
}

/// The rows of the frame's windows on transcripts that `natives` has words for.
pub(in crate::app::draw) fn rows(editor: &Editor, natives: Option<&NativeSessions>) -> Vec<Row> {
    let Some(natives) = natives else {
        return Vec::new();
    };
    (editor.frame().windows().iter())
        .filter_map(|(id, _)| {
            let cells = cells(editor, *id)?;
            let host = editor.window_by_id(*id)?.buffer();
            let words = natives.doing_words(host, cells.columns)?;
            Some(Row {
                window: *id,
                cells,
                words,
            })
        })
        .collect()
}

/// Whether window `id` has a row above its composer that no text is on, so that it says there what
/// its session does.
pub(in crate::app) fn has_row(editor: &Editor, id: WindowId) -> bool {
    cells(editor, id).is_some()
}

/// The cells of window `id`'s row above its composer, where it has one that no text is on.
fn cells(editor: &Editor, id: WindowId) -> Option<CellRect> {
    let window = editor.window_by_id(id)?;
    let host = window.buffer();
    if editor.dock_carrier(host) != Some(id) {
        return None;
    }
    let composer = editor.dock_window(host, DockSlot::Composer)?;
    let float = editor.frame().floated(composer)?;
    let area = editor.regions(id)?.text;
    if covered_from(editor, host) != Some(float.row) {
        return None;
    }
    let row = float.row.checked_sub(1).filter(|row| *row >= area.row)?;
    // The text's last row is the empty one after its last line.
    if editor.rows_past(id, row - area.row) > 1 {
        return None;
    }
    // As wide as the composer, which is as wide as the text.
    let right = (float.column + float.columns).min(area.column + area.columns);
    let column = area.column + INDENT;
    (column < right).then(|| CellRect {
        row,
        column,
        rows: 1,
        columns: right - column,
    })
}

/// The spans of each of `rows`.
pub(in crate::app::draw) fn spans(rows: &[Row]) -> Vec<Vec<Span<'_>>> {
    fn span((text, tone): &Piece) -> Span<'_> {
        Span {
            text,
            face: face(*tone),
        }
    }
    (rows.iter())
        .map(|row| row.words.iter().map(span).collect())
        .collect()
}

/// The line of each of `spans`.
pub(in crate::app::draw) fn lines<'a>(spans: &'a [Vec<Span<'a>>]) -> Vec<[&'a [Span<'a>]; 1]> {
    spans.iter().map(|spans| [&spans[..]]).collect()
}

/// Pushes the pane of each of `rows`, `lines` their lines, onto `list`: beside its composer's text,
/// over its panel's shadow.
pub(in crate::app::draw) fn panes<'a>(
    rows: &[Row],
    lines: &'a [[&'a [Span<'a>]; 1]],
    list: &mut Vec<Pane<'a>>,
) {
    list.extend(rows.iter().zip(lines).map(|(row, line)| Pane {
        // A transcript's own placeholder: only a composer's window has one else.
        id: pane_id(row.window, Part::Placeholder),
        region: row.cells,
        layer: TEXT,
        origin: None,
        background: None,
        panel: None,
        bands: Bands::NONE,
        rules: Rules::NONE,
        rows: PaneRows::Grid,
        content: PaneContent::Lines(line),
        dim: 0.0,
        lift: Lift::NONE,
    }));
}

/// The words of the window `id`'s row, for the dev socket.
#[cfg(any(test, feature = "dev"))]
pub(super) fn said(editor: &Editor, natives: &NativeSessions, id: WindowId) -> Option<String> {
    let row = (rows(editor, Some(natives)).into_iter()).find(|row| row.window == id)?;
    Some(row.words.into_iter().map(|(text, _)| text).collect())
}

#[cfg(test)]
mod tests;
