//! A tiled window's gutter rows as spans: each row's number, and in a review's two panes the
//! rows' bands carried across the gutter, so that a changed line's band runs from one pane
//! through the gutters to the other, and a bar in the first cell beside the current hunk's
//! rows, a cell the panes' gutters keep for it (ADR 0201).
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.

use oso_core::editor::{Editor, ReviewCells};
use oso_core::frame::CellRect;
use oso_core::window::WindowId;
use oso_render::{Bands, Face, Lift, Pane, PaneContent, PaneRows, Rules, Span};

use super::composer::{self, layers_of};
use super::preview::{docked_behind, drawn_regions};
use super::{Drawn, Part, pane_id};

/// The most cells of a gutter's filler row the shade covers.
const SHADE_CELLS: usize = 32;

/// [`SHADE_CELLS`] light shades, `░`, three bytes each.
const SHADE: &str = "░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░";

/// Whether the window `id` shows one of a review's two panes.
fn shows_a_pane(editor: &Editor, id: WindowId) -> bool {
    let Some(buffer) = editor.window_by_id(id).map(|window| window.buffer()) else {
        return false;
    };
    (editor.review_of(buffer))
        .and_then(|review| editor.review_panes(review))
        .is_some_and(|(old, new)| buffer == old || buffer == new)
}

/// The current hunk's bar, a left half block, in a pane's gutter's first cell (ADR 0201).
const MARK: &str = "\u{258c}";

/// A gutter row's band in a review's two panes: the face its row's band is in, and whether
/// the row is the current hunk's, its filler rows too.
#[derive(Clone, Copy, Debug)]
pub(super) struct Band {
    face: Face,
    current: bool,
}

/// The spans of a gutter row as [`rows_into`] made them: one, or the bar and the rest.
pub(super) fn spans<'s, 'a>(row: &'s [Span<'a>; 2]) -> &'s [Span<'a>] {
    if row[1].text.is_empty() {
        &row[..1]
    } else {
        &row[..]
    }
}

/// The frame rows `cells` has the current hunk's lines on, and its filler rows: those that
/// touch them, as no two hunks touch, an unchanged line always being between them.
fn current_rows(cells: &ReviewCells) -> Option<std::ops::Range<usize>> {
    let currents = [
        &cells.current_added,
        &cells.current_removed,
        &cells.current_changed,
    ];
    let rects = || currents.iter().flat_map(|list| list.iter());
    let start = rects().map(|rect| rect.row).min()?;
    let end = rects().map(|rect| rect.row + rect.rows).max()?;
    let mut rows = start..end;
    for rect in &cells.fillers {
        if rect.row == rows.end {
            rows.end += rect.rows;
        } else if rect.row + rect.rows == rows.start {
            rows.start = rect.row;
        }
    }
    Some(rows)
}

/// The band of each row of the window `id`'s text area from its top, as `cells` has them, if
/// it shows one of a review's two panes: none for a row with no band a gutter carries, and none
/// at all in any other window.
pub(super) fn bands_into(
    editor: &Editor,
    (id, cells): (WindowId, &ReviewCells),
    out: &mut Vec<Option<Band>>,
) {
    out.clear();
    if !shows_a_pane(editor, id) {
        return;
    }
    let top = editor
        .frame()
        .regions(id)
        .map_or(0, |regions| regions.text.row);
    let lists: [(&[CellRect], Face); 7] = [
        (&cells.added, Face::DiffAdded),
        (&cells.removed, Face::DiffRemoved),
        (&cells.changed, Face::DiffChanged),
        (&cells.current_added, Face::DiffAddedCurrent),
        (&cells.current_removed, Face::DiffRemovedCurrent),
        (&cells.current_changed, Face::DiffChangedCurrent),
        (&cells.fillers, Face::DiffFiller),
    ];
    let current_rows = current_rows(cells);
    for (list, face) in lists {
        for rect in list {
            let current = (current_rows.as_ref())
                .is_some_and(|span| span.start <= rect.row && rect.row + rect.rows <= span.end);
            let rows = rect.row.saturating_sub(top)..(rect.row + rect.rows).saturating_sub(top);
            if out.len() < rows.end {
                out.resize(rows.end, None);
            }
            out[rows].fill(Some(Band { face, current }));
        }
    }
}

/// Every row of a gutter, its text and whether it is the cursor's line, into `out`: its text in its row's band of `bands` if it has one, a
/// filler row's shaded, else in a line number's face; the current hunk's rows with the bar in
/// place of their first cell, which a pane's gutter keeps blank for it.
pub(super) fn rows_into<'a>(
    rows: impl Iterator<Item = (&'a str, bool)>,
    bands: &[Option<Band>],
    out: &mut Vec<[Span<'a>; 2]>,
) {
    const NONE: Span<'static> = Span {
        text: "",
        face: Face::Text,
    };
    for (index, (text, current)) in rows.enumerate() {
        let band = bands.get(index).copied().flatten();
        let shown = match band.map(|band| band.face) {
            Some(Face::DiffFiller) => &SHADE[..text.len().min(SHADE_CELLS) * '░'.len_utf8()],
            _ => text,
        };
        let span = match band {
            Some(Band { face, .. }) => Span { text: shown, face },
            None if current => Span {
                text,
                face: Face::LineNumberCurrent,
            },
            None => Span {
                text,
                face: Face::LineNumber,
            },
        };
        let first = shown.chars().next().map_or(0, char::len_utf8);
        match band {
            Some(Band { current: true, .. }) if first > 0 => out.push([
                Span {
                    text: MARK,
                    face: Face::DiffCurrentMark,
                },
                Span {
                    text: &shown[first..],
                    ..span
                },
            ]),
            _ => out.push([span, NONE]),
        }
    }
}

/// A gutter's sign column, its first cell if it has `signs`, and the rest, for the numbers.
pub(super) fn split_gutter(gutter: CellRect, signs: bool) -> (Option<CellRect>, CellRect) {
    if !signs || gutter.columns == 0 {
        return (None, gutter);
    }
    let column = CellRect {
        columns: 1,
        ..gutter
    };
    let rest = CellRect {
        column: gutter.column + 1,
        columns: gutter.columns - 1,
        ..gutter
    };
    (Some(column), rest)
}

/// Pushes every tiled window's sign column and gutter onto `list`, but those of the docks of the
/// window `C-x b` previews behind (ADR 0232).
pub(super) fn panes<'a>(
    editor: &'a Editor,
    drawn: &Drawn<'a>,
    docked: &[WindowId],
    list: &mut Vec<Pane<'a>>,
) {
    // Each row where the window's screen places its text's row (ADR 0246).
    let pane = |(id, layer), (region, screen), background, content| Pane {
        id,
        region,
        layer,
        origin: None,
        background,
        panel: None,
        bands: Bands::NONE,
        rules: Rules::NONE,
        rows: PaneRows::Screen(screen),
        content,
        dim: 0.0,
        lift: Lift::NONE,
    };
    let mut at = 0;
    for ((id, regions), cells) in editor.frame().windows().iter().zip(drawn.cells) {
        let rows = cells.gutter.rows().count();
        let gutter = drawn.gutters.get(at..at + rows).unwrap_or_default();
        at += rows;
        if docked_behind(editor, *id) {
            continue;
        }
        let regions = &drawn_regions(editor, *id, regions);
        // The sign column at the gutter's left, while a server follows the buffer (ADR 0138)
        // or it has a breakpoint (ADR 0371).
        let (signs, numbers) = split_gutter(regions.gutter, !cells.signs.is_empty());
        if let Some(signs) = signs {
            let its = (pane_id(*id, Part::Signs), layers_of(editor, *id)[0]);
            list.push(pane(
                its,
                (signs, &cells.screen),
                None,
                cells.signs.content(),
            ));
        }
        // `*Spaces*`' bar, over the text, as the pane has no gutter, and so no sign column.
        if let Some((edge, bars)) = cells.pane.bar(regions.text) {
            let its = (pane_id(*id, Part::Signs), layers_of(editor, *id)[1]);
            let content = PaneContent::Signs(bars);
            list.push(pane(its, (edge, &cells.screen), None, content));
        }
        // No band: the current line's number marks the line there. A composer's is on its float's
        // panel, or on its text's background while it is carved.
        let content = PaneContent::Lines(gutter);
        let its = (pane_id(*id, Part::Gutter), layers_of(editor, *id)[0]);
        let composer = docked.contains(id) && composer::is_composer(editor, *id);
        let floats = composer::float_of(editor, *id).is_some();
        let background =
            super::super::request::dock_face(editor, *id).filter(|_| composer && !floats);
        list.push(pane(its, (numbers, &cells.screen), background, content));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(row: usize, rows: usize) -> CellRect {
        CellRect {
            row,
            column: 0,
            rows,
            columns: 10,
        }
    }

    /// The current hunk's rows run over the filler rows that touch them, and no further.
    #[test]
    fn the_current_hunks_rows_take_the_filler_rows_that_touch_them() {
        let mut cells = ReviewCells::default();
        cells.current_changed = vec![rect(4, 2)];
        cells.current_added = vec![rect(6, 1)];
        cells.fillers = vec![rect(1, 1), rect(3, 1), rect(7, 2), rect(12, 1)];
        assert_eq!(current_rows(&cells), Some(3..9));
        assert_eq!(current_rows(&ReviewCells::default()), None);
    }

    fn band(face: Face, current: bool) -> Option<Band> {
        Some(Band { face, current })
    }

    /// The current hunk's rows, its filler rows too, take the bar in their first cell, which a
    /// pane's gutter keeps blank, so no digit is hidden; other rows keep their band's face
    /// (ADR 0201).
    #[test]
    fn the_current_hunks_rows_take_the_bar_in_the_cell_kept_for_it() {
        let rows = [
            (" 101 ", false),
            ("     ", false),
            (" 102 ", false),
            (" 103 ", true),
        ];
        let bands = [
            band(Face::DiffChangedCurrent, true),
            band(Face::DiffFiller, true),
            band(Face::DiffAdded, false),
            None,
        ];
        let mut out = Vec::new();
        rows_into(rows.into_iter(), &bands, &mut out);
        let shown: Vec<Vec<(&str, Face)>> = out
            .iter()
            .map(|row| {
                spans(row)
                    .iter()
                    .map(|span| (span.text, span.face))
                    .collect()
            })
            .collect();
        assert_eq!(
            shown,
            [
                vec![
                    (MARK, Face::DiffCurrentMark),
                    ("101 ", Face::DiffChangedCurrent)
                ],
                vec![(MARK, Face::DiffCurrentMark), ("░░░░", Face::DiffFiller)],
                vec![(" 102 ", Face::DiffAdded)],
                vec![(" 103 ", Face::LineNumberCurrent)],
            ]
        );
    }
}
