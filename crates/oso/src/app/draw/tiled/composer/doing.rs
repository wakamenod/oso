//! The row above a native session's composer, which says what the session does (ADR 0327, ADR
//! 0304): drawn on the blank row between the transcript's end and the float (ADR 0308), in line
//! with a reply's words; and while the person hid that, on the text's last row, over the footer.
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.
//!
//! - It is no text of the transcript's, so nothing that reads, searches or copies that meets it,
//!   and it is in the transcript's window, which agents never see.
//! - Where text of the transcript has the row, scrolled up, the row says nothing: the header says
//!   how long a turn runs ([`has_row`]).
//! - Nor while a request's line has it, whose keys are what the session waits for (ADR 0353).
//! - Beside a hidden draft's pill, which has the right of the same row, it ends before that.
//! - The mark of what runs draws as `*Spaces*` draws it, as an image unless `[ui] marks = "text"` (ADR 0355).
//! - Its words are quiet and not faint: on the current line, in the shadow of the composer's float, faint
//!   text is under 4.5:1 in `light` (a theme's test).

use oso_core::buffer::BufferId;
use oso_core::editor::Editor;
use oso_core::frame::CellRect;
use oso_core::window::{DockSlot, WindowId};
use oso_render::{Bands, Face, Lift, MarkedLines, Pane, PaneContent, PaneRows, Rules, Span};

use super::{TEXT, covered_from, is_composer, pill};
use crate::app::draw::tiled::{Part, pane_id};
use crate::app::sessions::NativeSessions;
use crate::sessions::native::doing::{Piece, Tone};

/// The columns of a transcript's text that stand before a reply's words.
const INDENT: usize = 2;

/// The blank after a mark drawn as an image, which is wider than its cell, besides the words' own.
const MARK_ROOM: &str = " ";

/// A window's row: the window, its cells, its words and whether they begin with an image.
pub(in crate::app::draw) struct Row {
    window: WindowId,
    cells: CellRect,
    words: Vec<Piece>,
    image: bool,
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

/// The rows of the frame's windows on transcripts that `natives` has words for, their marks drawn as
/// images unless `as_text`.
pub(in crate::app::draw) fn rows(
    editor: &Editor,
    natives: Option<&NativeSessions>,
    as_text: bool,
) -> Vec<Row> {
    let Some(natives) = natives else {
        return Vec::new();
    };
    let pills = pill::pills(editor, Some(natives));
    (editor.frame().windows().iter())
        .filter_map(|(id, _)| {
            let mut cells = cells(editor, *id)?;
            let host = editor.window_by_id(*id)?.buffer();
            let pill = (pills.iter()).find(|pill| pill.host == host && pill.cells.row == cells.row);
            if let Some(pill) = pill {
                // A blank between, which the pill's shadow reaches into.
                let most = pill.cells.column.saturating_sub(cells.column + 1);
                cells.columns = cells.columns.min(most);
            }
            let room = if as_text { 0 } else { MARK_ROOM.len() };
            let words = natives.doing_words(host, cells.columns.saturating_sub(room))?;
            let image = !as_text && matches!(words.first(), Some((_, Tone::Running)));
            Some(Row {
                window: *id,
                cells,
                words,
                image,
            })
        })
        .collect()
}

/// Whether window `id` has a row above its composer, or above its footer while the person hid that,
/// that no text is on, so that it says there what its session does.
pub(in crate::app) fn has_row(editor: &Editor, id: WindowId) -> bool {
    cells(editor, id).is_some()
}

/// The cells of window `id`'s row above its composer or its footer, where it has one that no text is
/// on.
fn cells(editor: &Editor, id: WindowId) -> Option<CellRect> {
    let window = editor.window_by_id(id)?;
    let host = window.buffer();
    if editor.dock_carrier(host) != Some(id) {
        return None;
    }
    let composer = editor.dock_window(host, DockSlot::Composer)?;
    let area = editor.regions(id)?.text;
    // The first row under it, and the column after it: as wide as the composer, which is as wide as
    // the text.
    let (under, right) = match editor.frame().floated(composer) {
        Some(float) if covered_from(editor, host) == Some(float.row) => {
            (float.row, float.column + float.columns)
        }
        Some(_) => return None,
        None if free_over_footer(editor, host, composer) => {
            let most = editor
                .session_text_width()
                .map_or(area.columns, |most| most + 1);
            (area.row + area.rows, area.column + most)
        }
        None => return None,
    };
    let row = under.checked_sub(1).filter(|row| *row >= area.row)?;
    // The text's last row is the empty one after its last line.
    if editor.rows_past(id, row - area.row) > 1 {
        return None;
    }
    let right = right.min(area.column + area.columns);
    let column = area.column + INDENT;
    (column < right).then(|| CellRect {
        row,
        column,
        rows: 1,
        columns: right - column,
    })
}

/// Whether `host`'s row over the footer is free for what its session does: the person hid its
/// `composer`, and no request's line is docked there, whose keys are what the session waits for.
fn free_over_footer(editor: &Editor, host: BufferId, composer: WindowId) -> bool {
    let asks = (editor.dock_window(host, DockSlot::Request))
        .is_some_and(|line| editor.regions(line).is_some());
    !asks && is_composer(editor, composer) && editor.dock_hidden(host, DockSlot::Composer)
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
        .map(|row| {
            let (mark, words) = row.words.split_at(usize::from(row.image));
            let room = row.image.then_some(Span {
                text: MARK_ROOM,
                face: Face::Prompt,
            });
            (mark.iter().map(span))
                .chain(room)
                .chain(words.iter().map(span))
                .collect()
        })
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
        content: PaneContent::MarkedLines(MarkedLines {
            lines: line,
            marks: if row.image { &[(0, 0)] } else { &[] },
        }),
        dim: 0.0,
        lift: Lift::NONE,
    }));
}

/// The words of the window `id`'s row, for the dev socket.
#[cfg(any(test, feature = "dev"))]
pub(super) fn said(editor: &Editor, natives: &NativeSessions, id: WindowId) -> Option<String> {
    let row = (rows(editor, Some(natives), false).into_iter()).find(|row| row.window == id)?;
    Some(row.words.into_iter().map(|(text, _)| text).collect())
}

#[cfg(test)]
mod tests;
