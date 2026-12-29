//! A composer whose draft is a shell command, as it is drawn (ADR 0374): its `!` in a colour of its
//! own, and in the row under its text the word `shell` in place of the permission mode and the model,
//! which are no command's, and where the send key runs it.
//!
//! Must not depend on: key presses or commands. Whether the send runs a command is `composer::says`'
//! to decide, never the drawing's, so that the look and the press cannot disagree.
//!
//! - The `!` is a label over its cell, as a jump's are, so its own glyph is not drawn under it. It
//!   gives way to a cursor, a region or a jump there.
//! - A place too long for the row is cut in its middle, and goes before the key does.

use oso_core::editor::Editor;
use oso_core::frame::{CellRect, WindowRegions};
use oso_core::minibuffer::{cells_of, cut_halves};
use oso_core::window::{Screen, WindowId};
use oso_render::{Face, Span};

use super::is_composer;
use super::said::{INDENT, LEFT, MARGIN, RIGHT, faint, span};
use crate::app::sessions::{NativeSessions, Says};
use crate::sessions::native::footer::{BETWEEN, SIDE};
use crate::sessions::native::sends::Outcome;

/// What the row says in place of the mode.
pub(super) const WORD: &str = "shell";
/// What stands before the place.
const IN: &str = " in ";
/// The fewest cells a place is cut to.
const MIN_PLACE: usize = 8;

/// Whether the send key runs what the composer in window `id` holds.
pub(super) fn runs(editor: &Editor, natives: Option<&NativeSessions>, id: WindowId) -> bool {
    (natives.zip(editor.window_by_id(id)))
        .and_then(|(natives, window)| natives.says_of(window.buffer()))
        .is_some_and(|says| says.outcome == Outcome::Runs)
        && is_composer(editor, id)
}

/// The cell of the `!` that makes the draft in window `id` a command, or none: it is no command, or a
/// cursor is on it or it is out of view.
pub(in crate::app::draw::tiled) fn sign(
    editor: &Editor,
    natives: Option<&NativeSessions>,
    (id, regions): (WindowId, &WindowRegions),
    screen: &Screen,
) -> Option<CellRect> {
    if !runs(editor, natives, id) {
        return None;
    }
    let window = editor.window_by_id(id)?;
    let shown = window.scroll().left == 0 && screen.rows().first()?.start == 0;
    let free = window.selections.iter().all(|at| at.cursor > 0);
    let text = regions.text;
    (shown && free && text.rows > 0 && text.columns > 0).then_some(CellRect {
        rows: 1,
        columns: 1,
        ..text
    })
}

/// The label over a sign's `cell`.
pub(in crate::app::draw::tiled) fn label<'a>(cell: CellRect) -> (CellRect, Span<'a>) {
    let sign = Span {
        text: "!",
        face: Face::ComposerShell,
    };
    (cell, sign)
}

/// The row's left: the word, and a side question's mark if one is unread.
pub(super) fn left<'a>(side: bool) -> [Span<'a>; LEFT] {
    let mut left = std::array::from_fn(|_| faint(""));
    left[0] = faint(INDENT);
    left[1] = Span {
        text: WORD,
        face: Face::ComposerShell,
    };
    if side {
        left[2] = faint(BETWEEN);
        left[3] = Span {
            text: SIDE,
            face: Face::DiagnosticInfo,
        };
    }
    left
}

/// The row's right in `columns` cells, the left's `taken` of them: the key, what it does and where.
pub(super) fn right<'a>(says: &'a Says, columns: usize, taken: usize) -> [Span<'a>; RIGHT] {
    let mut right = std::array::from_fn(|_| faint(""));
    let part = says.parts.first().map_or(&[][..], Vec::as_slice);
    let does: usize = part.iter().map(|piece| cells_of(piece.text())).sum();
    let Some(room) = columns.checked_sub(taken + 2 * MARGIN + does) else {
        return right;
    };
    for (to, piece) in right.iter_mut().zip(part) {
        *to = span(piece);
    }
    let Some(place) = says.place.as_deref() else {
        return right;
    };
    let room = room.saturating_sub(IN.len());
    let shown = match cut_halves(place, room) {
        None => [place, "", ""],
        Some((start, end)) if room >= MIN_PLACE => [start, "…", end],
        Some(_) => return right,
    };
    let after = std::iter::once(IN).chain(shown);
    for (to, text) in right.iter_mut().skip(part.len()).zip(after) {
        *to = faint(text);
    }
    right
}

#[cfg(test)]
#[path = "shell_tests.rs"]
mod tests;
