//! The room inside a float's panel (ADR 0299, as amended): a few points above its first row, a
//! thin line under a list's input row, and its keys on its last row, inside its frame. Whole rows
//! are kept for it by the float's layout; a float with none, as in a short window, has its rows
//! close together and its keys on the row it has for them, if any.
//!
//! Must not depend on: key presses or commands; this only reads where a float's parts are.

use oso_core::editor::Editor;
use oso_core::frame::{CellRect, FloatRegions};
use oso_render::{Face, InFloat, Inside, Pane, PaneRows};

use super::Parts;

/// The room inside the panel of the prompt `parts` shows; `chipped` if the edges of its cells have
/// chips.
pub(super) fn of_parts(editor: &Editor, parts: &Parts<'_>, chipped: bool) -> Inside {
    if editor.prompt_on_ask_line() {
        return Inside::NONE;
    }
    let regions = &parts.layout.regions;
    let mut inside = of_prompt(regions, parts.list.is_some() || parts.calendar.is_some());
    inside.selected_bar = parts.list.is_some();
    if chipped {
        // A source's chip is on the top edge of its cells (ADR 0315).
        inside.first = None;
    }
    // A question's answers are on its last row, with as much room below as above its label.
    let end = regions.inner.row + regions.inner.rows;
    let padded = regions.outer.row + regions.outer.rows > end;
    if parts.kind.is_question() && regions.inner.rows > 1 && padded {
        inside.keys = Some((end - 1, InFloat::Answers));
    }
    inside
}

/// Draws the rows of a list in `panes`, all but the count, which is on the `input` row, where a
/// float with `inside` has them.
pub(super) fn lower_list(panes: &mut [Pane<'_>], input: usize, inside: &Inside) {
    for pane in panes {
        if pane.region.row > input && matches!(pane.rows, PaneRows::Grid) {
            pane.rows = list_rows(inside);
        }
    }
}

/// The room inside a prompt's float at `regions`, with a line under its input row if it is a
/// `list`'s.
pub(in crate::app::draw) fn of_prompt(regions: &FloatRegions, list: bool) -> Inside {
    let (outer, inner) = (regions.outer, regions.inner);
    let above = inner.row > outer.row;
    Inside {
        sides: inner.column - outer.column,
        first: above.then_some(inner.row),
        line: (list && above).then(|| inner.row + inner.rows.max(1) - 1),
        keys: (regions.keys_row())
            .filter(|_| roomy(regions))
            .map(|row| (row, InFloat::Keys)),
        ..Inside::NONE
    }
}

/// The room inside the float of a buffer at `regions`: as much above its title's row as above a
/// prompt's label, and a bar, if it is `asked`, a call's questions' (ADR 0353).
pub(in crate::app::draw) fn of_view(regions: &FloatRegions, asked: bool) -> Inside {
    Inside {
        sides: regions.inner.column - regions.outer.column,
        first: title_row(regions).filter(|_| asked),
        bar: asked.then_some(Face::RequestTitle),
        keys: regions.keys_row().map(|row| (row, InFloat::ViewKeys)),
        ..Inside::NONE
    }
}

/// The row a float's title is on, inside its frame: the padding right above what it shows, if any.
pub(in crate::app::draw) fn title_row(regions: &FloatRegions) -> Option<usize> {
    (regions.inner.row > regions.outer.row).then(|| regions.inner.row - 1)
}

/// Where the rows of a list in a float with `inside` are drawn.
fn list_rows(inside: &Inside) -> PaneRows<'static> {
    match inside.line {
        Some(_) => PaneRows::InFloat(InFloat::List),
        None => PaneRows::Grid,
    }
}

/// Where the keys of a float with `inside` are drawn.
pub(in crate::app::draw) fn keys_rows(inside: &Inside) -> PaneRows<'static> {
    match inside.keys {
        Some((_, part)) => PaneRows::InFloat(part),
        None => PaneRows::Grid,
    }
}

/// Whether a float's layout keeps a row past its keys' for the room around them.
fn roomy(regions: &FloatRegions) -> bool {
    let end = regions.outer.row + regions.outer.rows;
    regions.keys_row().is_some_and(|keys| end > keys + 1)
}

/// The panel of an ask on a page's ask line, its cells `line`: a column wider at each side, as
/// the search card's (ADR 0323, section 4).
pub(in crate::app::draw) fn ask_panel(line: CellRect) -> CellRect {
    CellRect {
        column: line.column.saturating_sub(1),
        columns: line.columns + 2,
        ..line
    }
}
