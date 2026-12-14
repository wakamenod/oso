//! What a floating composer says on its float (ADR 0305, ADR 0308): what its send key does, on
//! its bottom edge at the right, the keys in the key face, and the mark on its first row; and
//! the colour its edge takes, the mode's unless the mode is quiet.
//!
//! Must not depend on: key presses or commands; a frame only reads what the sessions worked out
//! before it.
//!
//! - The first part always shows where it fits; the parts after it drop from the end.
//! - The words sit on a chip of the float's own fill, which the edge goes around.

use oso_core::editor::Editor;
use oso_core::frame::CellRect;
use oso_core::minibuffer::cells_of;
use oso_core::window::{DockSlot, WindowId};
use oso_render::{Bands, Edge, EdgeChip, Face, Pane, PaneContent, PaneRows, Rules, Span};

use super::{OVER_TEXT, float_of, is_composer};
use crate::app::draw::tiled::footer;
use crate::app::draw::tiled::{Part, WindowCells, pane_id};
use crate::app::sessions::{NativeSessions, Says};
use crate::sessions::native::sends::{MarkKind, Piece};

/// The columns the words keep from the float's corners, as other floats' do.
const CORNER: usize = 2;
/// What stands between two parts.
const BETWEEN: &str = " · ";
/// The most spans a composer's words take: two parts of at most three pieces, and what is
/// between them.
const MOST: usize = 7;

/// A floating composer's words: its window, the chip they are on, and their spans, the unused
/// ones empty.
pub(in crate::app::draw) type Row<'a> = (WindowId, [EdgeChip; 1], [Span<'a>; MOST]);

/// The line of a composer's words.
pub(in crate::app::draw) type Line<'a> = [&'a [Span<'a>]; 1];

/// The words of every floating composer of the frame, as `natives` worked them out.
pub(in crate::app::draw) fn rows<'a>(
    editor: &Editor,
    natives: Option<&'a NativeSessions>,
) -> Vec<Row<'a>> {
    let Some(natives) = natives else {
        return Vec::new();
    };
    (editor.frame().windows().iter())
        .filter_map(|(id, _)| row(editor, natives, *id))
        .collect()
}

/// Floating composer `id`'s words, if it has any that fit.
fn row<'a>(editor: &Editor, natives: &'a NativeSessions, id: WindowId) -> Option<Row<'a>> {
    let float = float_of(editor, id).filter(|_| is_composer(editor, id))?;
    let (host, _) = editor.window_by_id(id)?.docked()?;
    let says = natives.says(host)?;
    let room = float.columns.saturating_sub(2 * CORNER);
    let mut spans: [Span<'a>; MOST] = std::array::from_fn(|_| blank());
    let mut used = 0;
    let mut width = 0;
    for (index, part) in says.parts.iter().enumerate() {
        let between = if index == 0 { 0 } else { cells_of(BETWEEN) };
        let cells: usize = part.iter().map(|piece| cells_of(text(piece))).sum();
        if width + between + cells > room || used + usize::from(index > 0) + part.len() > MOST {
            break;
        }
        if index > 0 {
            spans[used] = dim(BETWEEN);
            used += 1;
        }
        for piece in part {
            spans[used] = span(piece);
            used += 1;
        }
        width += between + cells;
    }
    if width == 0 {
        return None;
    }
    let cells = CellRect {
        row: float.row + float.rows - 1,
        column: float.column + float.columns - CORNER - width,
        rows: 1,
        columns: width,
    };
    let chip = EdgeChip {
        cells,
        edge: Edge::Bottom,
        pill: None,
    };
    Some((id, [chip], spans))
}

/// The line of each of `rows`.
pub(in crate::app::draw) fn lines<'a>(rows: &'a [Row<'a>]) -> Vec<Line<'a>> {
    (rows.iter())
        .map(|(_, _, spans)| {
            let used = spans.iter().rposition(|span| !span.text.is_empty());
            [&spans[..used.map_or(0, |last| last + 1)]]
        })
        .collect()
}

/// The chips on composer `id`'s float, from `rows`.
pub(super) fn chips<'a>(rows: &'a [Row<'a>], id: WindowId) -> &'a [EdgeChip] {
    (rows.iter())
        .find(|(of, _, _)| *of == id)
        .map_or(&[], |(_, chip, _)| &chip[..])
}

/// Pushes the pane of composer `id`'s words, as `said` has them and their lines, onto `list`,
/// on its bottom edge at the right.
pub(super) fn pane<'a>(
    (rows, lines): (&'a [Row<'a>], &'a [Line<'a>]),
    id: WindowId,
    list: &mut Vec<Pane<'a>>,
) {
    let found = rows.iter().zip(lines).find(|((of, _, _), _)| *of == id);
    if let Some(((_, [chip], _), line)) = found {
        list.push(Pane {
            id: pane_id(id, Part::Said),
            region: chip.cells,
            layer: OVER_TEXT,
            // On its host's grid, as the composer's other panes are.
            origin: None,
            background: None,
            panel: None,
            bands: Bands::NONE,
            rules: Rules::NONE,
            rows: PaneRows::OnEdge(chip.edge),
            content: PaneContent::Lines(line),
            dim: 0.0,
        });
    }
}

/// The face of composer `id`'s float's edge: its session's mode's, unless the mode is quiet,
/// which keeps the float's own (ADR 0305, Q4).
pub(super) fn edge_face(editor: &Editor, natives: Option<&NativeSessions>, id: WindowId) -> Face {
    let host = editor.window_by_id(id).and_then(|window| window.docked());
    let tone = host.and_then(|(host, slot)| {
        let footer = natives?
            .footer(host)
            .filter(|_| slot == DockSlot::Composer)?;
        Some(footer.tone())
    });
    tone.map_or(Face::FloatEdge, footer::edge_face)
}

/// Puts the mark of what each composer's send key does in its gutter's row that holds one, in
/// `numbers`, which holds the gutter rows of every window of `cells`, one after another.
pub(in crate::app::draw) fn mark<'a>(
    editor: &Editor,
    natives: Option<&'a NativeSessions>,
    cells: &[WindowCells],
    numbers: &mut [[Span<'a>; 2]],
) {
    let Some(natives) = natives else {
        return;
    };
    let mut at = 0;
    for ((id, _), cells) in editor.frame().windows().iter().zip(cells) {
        let rows = at..at + cells.gutter.rows().count();
        at = rows.end;
        let says = (editor.window_by_id(*id))
            .filter(|_| is_composer(editor, *id))
            .and_then(|window| natives.says_of(window.buffer()));
        let row = (numbers.get_mut(rows))
            .and_then(|rows| rows.iter_mut().find(|row| !row[0].text.trim().is_empty()));
        if let (Some(says), Some(row)) = (says, row) {
            *row = mark_spans(says);
        }
    }
}

/// The spans of `says`' mark, the mark in the face of its kind and a space after it: a send's in
/// the panel's text, a queue's dim, a put back's as information (ADR 0308, Q4).
fn mark_spans(says: &Says) -> [Span<'static>; 2] {
    let face = match says.outcome.mark_kind() {
        MarkKind::Sends => Face::Float,
        MarkKind::Queues => Face::Prompt,
        MarkKind::PutsBack => Face::DiagnosticInfo,
    };
    [
        Span {
            text: says.outcome.mark(),
            face,
        },
        Span {
            text: " ",
            face: Face::Text,
        },
    ]
}

fn blank() -> Span<'static> {
    dim("")
}

fn dim(text: &str) -> Span<'_> {
    Span {
        text,
        face: Face::Prompt,
    }
}

fn text(piece: &Piece) -> &str {
    match piece {
        Piece::Key(text) | Piece::Words(text) => text,
        Piece::Warning(text) => text,
    }
}

fn span(piece: &Piece) -> Span<'_> {
    let face = match piece {
        Piece::Key(_) => Face::Key,
        Piece::Words(_) => Face::Prompt,
        Piece::Warning(_) => Face::Warning,
    };
    Span {
        text: text(piece),
        face,
    }
}

#[cfg(test)]
mod tests;
