//! A jump's labels in a tiled window, over its text, as a frame lists them (ADR 0116), the
//! shade a review pane's filler rows are drawn in (ADR 0199), and what the debugger shows
//! behind lines (ADR 0371).
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.

use oso_core::editor::LineEnd;
use oso_core::frame::CellRect;
use oso_render::{Face, Span};

use super::WindowCells;
use super::composer::shell;

impl WindowCells {
    /// Shows no breakpoint, nothing behind a line and no stopped line in a frame an agent sees (ADR 0371).
    pub(in crate::app::draw) fn hide_debugger(&mut self) {
        self.signs.hide_debugger();
        self.line_ends.clear();
    }
}

/// A jump's labels in a window over its text: each label's first key in [`Face::JumpLabel`],
/// and the keys after it in [`Face::JumpLabelNext`], in the order the editor gives them, by
/// row and then column (ADR 0116); and a review pane's shaded filler rows (ADR 0199), each
/// row one label, in that order with them; and what the debugger shows behind lines (ADR 0371).
pub(super) fn labels_of<'a>(cells: &'a WindowCells, out: &mut Vec<(CellRect, Span<'a>)>) {
    let start = out.len();
    out.extend(sign_of(cells).map(shell::label));
    jump_labels(cells, out);
    shade_of(cells, out);
    let line_ends = &cells.line_ends;
    out.extend(line_ends.shown.iter().map(|(at, text, kind)| {
        let text = &line_ends.text[text.clone()];
        let face = match kind {
            LineEnd::Quiet => Face::InlayHint,
            LineEnd::Changed => Face::SessionAlert,
        };
        (*at, Span { text, face })
    }));
    // The renderer takes a window's labels sorted by row, then column; a jump in a pane may
    // put labels among its shaded rows, and a line's end stands among both. A row's shade starts past
    // its labels, and what is behind a line past its text, so no two start in the same cell.
    let kinds = [
        cells.review.fillers.is_empty(),
        cells.jump.labels.is_empty(),
        line_ends.shown.is_empty(),
    ];
    if kinds.iter().filter(|none| !**none).count() > 1 {
        out[start..].sort_unstable_by_key(|(cells, _)| (cells.row, cells.column));
    }
}

/// The cell of a shell command's `!` (ADR 0374), while no region or jump is over the window's text.
fn sign_of(cells: &WindowCells) -> Option<CellRect> {
    let free = cells.region.is_empty() && cells.jump.labels.is_empty();
    cells.sign.filter(|_| free)
}

/// A jump's labels, as [`labels_of`] says.
fn jump_labels<'a>(cells: &'a WindowCells, out: &mut Vec<(CellRect, Span<'a>)>) {
    let jump = &cells.jump;
    for label in &jump.labels {
        let text = &jump.text[label.keys.clone()];
        let (first, rest) = text.split_at(text.len().min(1));
        let one = CellRect {
            columns: 1,
            ..label.cells
        };
        out.push((
            one,
            Span {
                text: first,
                face: Face::JumpLabel,
            },
        ));
        if !rest.is_empty() {
            let after = CellRect {
                column: label.cells.column + 1,
                columns: label.cells.columns - 1,
                ..label.cells
            };
            out.push((
                after,
                Span {
                    text: rest,
                    face: Face::JumpLabelNext,
                },
            ));
        }
    }
}

/// How many entries [`labels_of`] gives for a window.
pub(super) fn label_runs(cells: &WindowCells) -> usize {
    let labels = &cells.jump.labels;
    labels.len()
        + usize::from(sign_of(cells).is_some())
        + labels
            .iter()
            .filter(|label| label.cells.columns > 1)
            .count()
        + shaded(cells).count()
        + cells.line_ends.shown.len()
}

/// The most cells of a filler row the shade covers; a row wider than this is shaded that far.
const SHADE_CELLS: usize = 512;

/// [`SHADE_CELLS`] light shades, `░`, three bytes each.
const SHADE: &str = {
    const BYTES: [u8; SHADE_CELLS * 3] = {
        let mut bytes = [0; SHADE_CELLS * 3];
        let mut at = 0;
        while at < SHADE_CELLS {
            bytes[at * 3] = 0xe2;
            bytes[at * 3 + 1] = 0x96;
            bytes[at * 3 + 2] = 0x91;
            at += 1;
        }
        bytes
    };
    match std::str::from_utf8(&BYTES) {
        Ok(text) => text,
        Err(_) => panic!("a light shade is UTF-8"),
    }
};

/// A review pane's filler rows, each shaded in [`Face::DiffFiller`], over the band behind them
/// (ADR 0199): a row that holds nothing, beside a line only the other side has.
fn shade_of<'a>(cells: &'a WindowCells, out: &mut Vec<(CellRect, Span<'a>)>) {
    for cells in shaded(cells) {
        let text = &SHADE[..cells.columns * '░'.len_utf8()];
        out.push((
            cells,
            Span {
                text,
                face: Face::DiffFiller,
            },
        ));
    }
}

/// The cells [`shade_of`] shades, a filler row's at a time, at most [`SHADE_CELLS`] each.
///
/// The shade starts at the row's second cell, where a line's text starts after its sign, and
/// past a jump's labels on the row: a filler row is empty, so a cursor on it, the other pane's
/// hollow one too, and a jump's label on its start are in its first cells, which labels would
/// otherwise draw over.
fn shaded(cells: &WindowCells) -> impl Iterator<Item = CellRect> + '_ {
    let labels = &cells.jump.labels;
    cells.review.fillers.iter().flat_map(move |fill| {
        (fill.row..fill.row + fill.rows).filter_map(move |row| {
            let after_labels = (labels.iter())
                .filter(|label| label.cells.row == row)
                .map(|label| label.cells.column + label.cells.columns)
                .max();
            let start = (fill.column + 1).max(after_labels.unwrap_or(0));
            let columns = (fill.column + fill.columns)
                .saturating_sub(start)
                .min(SHADE_CELLS);
            (columns > 0).then_some(CellRect {
                row,
                rows: 1,
                column: start,
                columns,
            })
        })
    })
}

#[cfg(test)]
mod tests {
    use oso_core::editor::LabelCells;

    use super::*;

    fn rect(row: usize, column: usize, rows: usize, columns: usize) -> CellRect {
        CellRect {
            row,
            column,
            rows,
            columns,
        }
    }

    /// A pane's filler rows are each one label of shades from the row's second cell, past a
    /// jump's labels on it, and a jump's labels among them keep the renderer's order, by row,
    /// then column (ADR 0199).
    #[test]
    fn filler_rows_are_shaded_and_go_in_order_with_a_jumps_labels() {
        let mut cells = WindowCells::default();
        cells.review.fillers.push(rect(2, 4, 2, 3));
        cells.jump.text.push_str("ab");
        cells.jump.labels.push(LabelCells {
            cells: rect(1, 6, 1, 1),
            keys: 0..1,
        });
        // A label on a filler row's start, as a jump to line starts puts one: the shade starts
        // past it.
        cells.jump.labels.push(LabelCells {
            cells: rect(3, 4, 1, 2),
            keys: 0..2,
        });
        cells.jump.labels.push(LabelCells {
            cells: rect(5, 4, 1, 1),
            keys: 0..1,
        });
        let mut out = Vec::new();
        labels_of(&cells, &mut out);
        assert_eq!(out.len(), label_runs(&cells));
        let drawn: Vec<_> = out
            .iter()
            .map(|(cells, span)| (cells.row, cells.column, cells.columns, span.text))
            .collect();
        assert_eq!(
            drawn,
            [
                (1, 6, 1, "a"),
                (2, 5, 2, "░░"),
                (3, 4, 1, "a"),
                (3, 5, 1, "b"),
                (3, 6, 1, "░"),
                (5, 4, 1, "a"),
            ]
        );
    }

    /// A breakpoint's condition goes among a jump's labels by its row, and an agent's picture has none
    /// (ADR 0371).
    #[test]
    fn a_condition_goes_in_order_with_a_jumps_labels_and_not_to_an_agent() {
        let mut cells = WindowCells::default();
        cells.jump.text.push('a');
        for row in [1, 5] {
            cells.jump.labels.push(LabelCells {
                cells: rect(row, 0, 1, 1),
                keys: 0..1,
            });
        }
        cells.line_ends.text.push_str("if i*");
        let shown = &mut cells.line_ends.shown;
        shown.push((rect(3, 9, 1, 4), 0..4, LineEnd::Quiet));
        shown.push((rect(3, 15, 1, 1), 4..5, LineEnd::Changed));
        let drawn = |cells: &WindowCells| {
            let mut out = Vec::new();
            labels_of(cells, &mut out);
            assert_eq!(out.len(), label_runs(cells));
            let rows = out.iter().map(|(at, span)| (at.row, span.text.to_owned()));
            rows.collect::<Vec<_>>()
        };
        let of = |row, text: &str| (row, text.to_owned());
        let all = [of(1, "a"), of(3, "if i"), of(3, "*"), of(5, "a")];
        assert_eq!(drawn(&cells), all);
        cells.hide_debugger();
        assert_eq!(drawn(&cells), [of(1, "a"), of(5, "a")]);
    }
}
