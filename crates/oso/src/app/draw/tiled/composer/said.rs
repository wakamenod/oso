//! What a floating composer says (ADR 0305, ADR 0308, as amended): in the row under its text, inside
//! its float, its session's footer at the left, the permission mode and its key, a side question's
//! mark and the model, and what its send key does at the right, the keys in the key face; the mark on
//! its first row; and its edge, which is lit while the keys go to it.
//!
//! Must not depend on: key presses or commands; a frame only reads what the sessions worked out
//! before it.
//!
//! - What the row says at a width is [`Footer::band`]'s: here it only gets its faces and cells.
//! - The two sides are panes of their own, side by side, so that neither is ever over the other.
//! - A shell command's row is `shell`'s (ADR 0374).
//! - What goes with the draft has the row above (ADR 0373). A float with no room for that says it in
//!   place of what the send key does. While a name in the draft stops every send, the keys that send
//!   are as faint as their words.

use oso_core::buffer::BufferId;
use oso_core::editor::Editor;
use oso_core::frame::CellRect;
use oso_core::minibuffer::cells_of;
use oso_core::window::WindowId;
use oso_render::{Bands, Face, Lift, Pane, PaneContent, PaneRows, Rules, Span};

use super::{OVER_TEXT, attached_of, band_of, is_composer, shell};
use crate::app::draw::tiled::{Part, WindowCells, footer, pane_id};
use crate::app::sessions::{NativeSessions, Says};
use crate::sessions::native::attaches::Attaches;
use crate::sessions::native::footer::{BETWEEN, Band, Footer, SIDE, Sends, warning};
use crate::sessions::native::sends::{MarkKind, Outcome, Piece};

/// What the row starts with: its words are in line with the composer's text.
pub(super) const INDENT: &str = "  ";
/// The blank column after the row's words.
pub(super) const MARGIN: usize = 1;
/// The spans the left takes: its indent, the mode, where it was set and its key, what is between,
/// the side question's mark, what is between, and the model.
pub(super) const LEFT: usize = 8;
/// The most spans what the send key does takes: two parts of at most three pieces, and what is
/// between them.
pub(super) const RIGHT: usize = 7;

/// The row under a floating composer's text: the composer's window, and each side's cells and spans,
/// the unused ones empty.
pub(in crate::app::draw) struct Row<'a> {
    pub(super) id: WindowId,
    left: (CellRect, [Span<'a>; LEFT]),
    pub(super) right: (CellRect, [Span<'a>; RIGHT]),
    /// What goes with the draft, in the row above.
    pub(super) attached: Option<(CellRect, [Span<'a>; 2])>,
}

/// The columns the words of what goes with the draft have in `cells`, their row: what they say there
/// is what the person was told.
pub(in crate::app) fn attached_room(cells: CellRect) -> usize {
    cells.columns.saturating_sub(INDENT.len() + MARGIN)
}

/// The lines of a row: its left's, its right's, and what goes with the draft.
pub(in crate::app::draw) type Line<'a> = [[&'a [Span<'a>]; 1]; 3];

/// The row of every floating composer of the frame, as `natives` worked them out.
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

/// What the row of the composer of the session whose transcript is `host` says, and its cells.
fn band<'a>(
    editor: &Editor,
    natives: &'a NativeSessions,
    host: BufferId,
) -> Option<(CellRect, Band<'a>, &'a Says)> {
    let cells = band_of(editor, host)?;
    let (footer, says): (&Footer, _) = (natives.footer(host)?, natives.says(host)?);
    let key = natives
        .placeholder()
        .map_or("", |says| says.cycles.as_str());
    let room = cells.columns.saturating_sub(INDENT.len() + MARGIN);
    let side = natives.side_unread(host);
    Some((cells, footer.band(room, (key, side), &says.parts), says))
}

/// The row of floating composer `id`, if it has room for one.
fn row<'a>(editor: &Editor, natives: &'a NativeSessions, id: WindowId) -> Option<Row<'a>> {
    let (host, _) = (editor.window_by_id(id)?.docked()).filter(|_| is_composer(editor, id))?;
    let (cells, band, says) = band(editor, natives, host)?;
    let parts = &band.left;
    let side = if band.side { SIDE } else { "" };
    let between = |before: bool, after: &str| {
        let shown = before && !after.is_empty();
        faint(if shown { BETWEEN } else { "" })
    };
    let mut left = [
        faint(INDENT),
        Span {
            text: parts.mode,
            face: footer::face(parts.tone),
        },
        // It says that something is off, so it is not faint.
        Span {
            text: parts.strayed,
            face: Face::Prompt,
        },
        faint(parts.then),
        between(!parts.mode.is_empty(), side),
        Span {
            text: side,
            face: Face::DiagnosticInfo,
        },
        between(!parts.mode.is_empty() || band.side, parts.model),
        faint(parts.model),
    ];
    let goes = natives.attaches(host);
    let mut right = sends(&band, says, goes.is_some_and(|goes| goes.warns));
    if says.outcome == Outcome::Runs {
        left = shell::left(natives.side_unread(host));
        let taken = left.iter().map(|span| cells_of(span.text)).sum();
        right = shell::right(says, cells.columns, taken);
    }
    let above = goes.and(attached_of(editor, host));
    let words = |goes: &'a Attaches, room| Span {
        text: goes.at(room),
        face: if goes.warns {
            Face::Warning
        } else {
            Face::Prompt
        },
    };
    if let (Some(goes), None) = (goes, above) {
        let mode: usize = left.iter().map(|span| cells_of(span.text)).sum();
        let room = cells.columns.saturating_sub(mode + 2 * MARGIN);
        right = std::array::from_fn(|_| faint(""));
        right[0] = words(goes, room);
    }
    let attached = goes
        .zip(above)
        .map(|(goes, cells)| (cells, [faint(INDENT), words(goes, attached_room(cells))]));
    let width = right.iter().map(|span| cells_of(span.text)).sum::<usize>();
    let taken = if width == 0 { 0 } else { width + MARGIN }.min(cells.columns);
    let at = |column, columns| CellRect {
        column: cells.column + column,
        columns,
        ..cells
    };
    let beside = cells.columns - taken;
    Some(Row {
        id,
        left: (at(0, beside), left),
        right: (at(beside, width.min(taken)), right),
        attached,
    })
}

/// What the send key does, as `band` has room for it, with the keys that send faint while something in
/// the draft has `stopped` every send.
fn sends<'a>(band: &Band<'a>, says: &'a Says, stopped: bool) -> [Span<'a>; RIGHT] {
    let mut right: [Span<'a>; RIGHT] = std::array::from_fn(|_| faint(""));
    let mut room = right.iter_mut();
    let mut say = |said: Span<'a>| {
        if let Some(span) = room.next() {
            *span = said;
        }
    };
    match band.sends {
        Sends::Warning => warning(&says.parts).into_iter().for_each(|p| say(span(p))),
        Sends::Parts(shown) => {
            for (index, part) in says.parts.iter().take(shown).enumerate() {
                if index > 0 {
                    say(faint(BETWEEN));
                }
                // Leaving an edit, its second part, sends nothing, so nothing stops it.
                let leaves = index > 0 && says.outcome == Outcome::PutsBack;
                let of = if stopped && !leaves { unusable } else { span };
                part.iter().for_each(|piece| say(of(piece)));
            }
        }
    }
    right
}

/// The lines of each of `rows`.
pub(in crate::app::draw) fn lines<'a>(rows: &'a [Row<'a>]) -> Vec<Line<'a>> {
    fn used<'a>(spans: &'a [Span<'a>]) -> &'a [Span<'a>] {
        let last = spans.iter().rposition(|span| !span.text.is_empty());
        &spans[..last.map_or(0, |last| last + 1)]
    }
    (rows.iter())
        .map(|row| {
            let attached = (row.attached.as_ref()).map_or(&[][..], |(_, spans)| used(spans));
            [[used(&row.left.1)], [used(&row.right.1)], [attached]]
        })
        .collect()
}

/// Pushes the panes of composer `id`'s row, as `said` has them and their lines, onto `list`: inside
/// its float, under its text, the left's and the right's side by side.
pub(super) fn pane<'a>(
    (rows, lines): (&'a [Row<'a>], &'a [Line<'a>]),
    id: WindowId,
    list: &mut Vec<Pane<'a>>,
) {
    let Some((row, [left, right, attached])) = rows.iter().zip(lines).find(|(row, _)| row.id == id)
    else {
        return;
    };
    let above = (row.attached.as_ref()).map(|(cells, _)| (Part::Attached, *cells, attached));
    let under = [
        (Part::Footer, row.left.0, left),
        (Part::Said, row.right.0, right),
    ];
    for (part, region, line) in under.into_iter().chain(above) {
        if region.columns == 0 {
            continue;
        }
        list.push(Pane {
            id: pane_id(id, part),
            region,
            layer: OVER_TEXT,
            // On its host's grid, as the composer's other panes are.
            origin: None,
            background: None,
            panel: None,
            bands: Bands::NONE,
            rules: Rules::NONE,
            rows: PaneRows::Lowered,
            content: PaneContent::Lines(line),
            dim: 0.0,
            lift: Lift::NONE,
        });
    }
}

/// What the row of the composer of the session whose transcript is `host` says of its footer, as the
/// dev socket has a footer: the mode, then the side question's mark and the model.
#[cfg(feature = "dev")]
pub(in crate::app::draw::tiled) fn footer(
    editor: &Editor,
    natives: &NativeSessions,
    host: BufferId,
) -> Option<String> {
    let (_, band, says) = band(editor, natives, host)?;
    if says.outcome == Outcome::Runs {
        return Some(shell::WORD.to_owned());
    }
    let parts = &band.left;
    let mode = format!("{}{}{}", parts.mode, parts.strayed, parts.then);
    let side = if band.side { SIDE } else { "" };
    let gap = if band.side && !parts.model.is_empty() {
        "  "
    } else {
        ""
    };
    Some(format!("{mode}  {side}{gap}{}", parts.model))
}

/// The face of composer `id`'s float's edge: the card in use's while the keys go to it and oso has the
/// `focus`, so that the side of the conversation they go to is plain to see; else a card's beside it
/// (ADR 0308), also while they go to the request's line above it (ADR 0353). The mode's colour is its
/// words' alone; a shell command has an edge of its own in place of the card in use's (ADR 0374).
pub(super) fn edge_face(
    editor: &Editor,
    natives: Option<&NativeSessions>,
    focus: bool,
    id: WindowId,
) -> Face {
    if focus && editor.window().id() == id {
        match shell::runs(editor, natives, id) {
            true => Face::ComposerShell,
            false => Face::PaneEdgeFocused,
        }
    } else {
        Face::PaneEdge
    }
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
/// the float's text, a queue's dim, a put back's as information (ADR 0308, Q4); a shell command's is a
/// blank, as its own `!` says it.
fn mark_spans(says: &Says) -> [Span<'static>; 2] {
    let face = match says.outcome.mark_kind() {
        MarkKind::Sends | MarkKind::Steers => Face::Float,
        MarkKind::Queues => Face::Prompt,
        MarkKind::PutsBack => Face::DiagnosticInfo,
        MarkKind::Runs => Face::Text,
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

pub(super) fn faint(text: &str) -> Span<'_> {
    Span {
        text,
        face: Face::SessionFaint,
    }
}

pub(super) fn span(piece: &Piece) -> Span<'_> {
    let face = match piece {
        Piece::Key(_) => Face::Key,
        Piece::Words(_) => Face::SessionFaint,
        Piece::Warning(_) => Face::Warning,
    };
    Span {
        text: piece.text(),
        face,
    }
}

/// `piece` of what a key does that does nothing now.
fn unusable(piece: &Piece) -> Span<'_> {
    match piece {
        Piece::Key(key) => faint(key),
        Piece::Words(_) | Piece::Warning(_) => span(piece),
    }
}

#[cfg(test)]
pub(super) mod tests;
