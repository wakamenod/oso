//! What `*Spaces*` has behind its rows in the side window (ADR 0140, "A calm pane, as amended"):
//! a faint fill under the session shown's, and one accent bar, a third of a cell wide, at the
//! edge: the session shown's, or, only while the pane is selected, that of the row at point,
//! whose fill is the point's. So the pane not selected marks no row as point's, and whether it
//! has the person's keys shows. On the lit beat of the blink, the mark of a waiting row and of a
//! roll-up is on a fill of its own.
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.

use std::ops::Range;

use oso_core::buffer::{Buffer, Mode};
use oso_core::editor::Editor;
use oso_core::frame::CellRect;
use oso_core::syntax::{Highlight, Highlights};
use oso_core::window::{Screen, ScreenRow, WindowId};
use oso_render::Face;

use crate::sessions::list::SpaceBands;

/// What the side window draws behind the list's text, kept from frame to frame.
#[derive(Default)]
pub(super) struct SpacesFills {
    /// The rows of the session the tree's window shows, whether the pane is selected or not.
    pub(super) shown: Vec<CellRect>,
    pub(super) point: Vec<CellRect>,
    /// The cells drawn inverse on the blink's lit beat.
    pub(super) lit: Vec<CellRect>,
    /// For each row of the text, the accent bar at its edge, if it has one; empty in a window
    /// with none.
    pub(super) bars: Vec<Option<Face>>,
    /// The list's faces with those of the row at point in place, while the pane is selected.
    at_point: Option<Highlights>,
}

impl SpacesFills {
    /// Fills in what window `id`, as `screen` shows it, draws behind `*Spaces*` when it is the
    /// side window showing it: the session shown's rows, from `bands`, and the row at point from
    /// `band`, the current line's band the editor gave, which it takes over.
    pub(super) fn fill(
        &mut self,
        (editor, bands): (&Editor, &SpaceBands),
        (id, screen): (WindowId, &Screen),
        band: &mut Vec<CellRect>,
    ) {
        self.shown.clear();
        self.point.clear();
        self.lit.clear();
        self.bars.clear();
        self.at_point = None;
        if editor.side_window() != Some(id) {
            return;
        }
        let shows_list = (editor.window_by_id(id))
            .and_then(|window| editor.buffer(window.buffer()))
            .is_some_and(|buffer| buffer.mode() == Mode::Sessions);
        let regions = editor.frame().windows().iter().find(|(w, _)| *w == id);
        let (true, Some((_, regions))) = (shows_list, regions) else {
            return;
        };
        let text = regions.text;
        for (index, row) in screen.in_view(text.rows).iter().enumerate() {
            // A block's rows below a line hold no text and take no fill (ADR 0250).
            if row.block.is_some() {
                continue;
            }
            let at = text.row + index;
            if bands.shown.binary_search(&row.line).is_ok() {
                push_row(&mut self.shown, text, at);
            }
            push_lit(&mut self.lit, &bands.lit, (row, at), text);
        }
        let selected = editor.tiled().0.id() == id;
        if selected {
            self.point.append(band);
            self.at_point = quiet_at_point(editor);
        }
        band.clear();
        let barred = if selected { &self.point } else { &self.shown };
        for rect in barred {
            let first = rect.row.saturating_sub(text.row);
            let end = first + rect.rows;
            if self.bars.len() < end {
                self.bars.resize(end, None);
            }
            self.bars[first..end].fill(Some(Face::SessionPointBar));
        }
    }

    /// The faces `buffer` is drawn in: its own, or, for the list with point in it, those with the
    /// row at point's.
    pub(super) fn faces<'a>(&'a self, buffer: &'a Buffer) -> Option<&'a Highlights> {
        let list = buffer.mode() == Mode::Sessions;
        (self.at_point.as_ref().filter(|_| list)).or_else(|| buffer.highlights())
    }

    /// The bar over the text in `text`, where the window has one: the cells it is drawn in, the
    /// first of each row, which the list leaves blank for it, and the rows that have it.
    pub(super) fn bar(&self, text: CellRect) -> Option<(CellRect, &[Option<Face>])> {
        let edge = CellRect {
            columns: text.columns.min(1),
            ..text
        };
        (!self.bars.is_empty()).then_some((edge, &self.bars))
    }
}

/// The faces of the selected tiled window's buffer with what is faint on the line at point quiet: point's
/// fill is too light behind the faint text (ADR 0354). `None` where nothing there is faint. A copy
/// of the faces, which is O(1), as moving point does not make the list again.
fn quiet_at_point(editor: &Editor) -> Option<Highlights> {
    let (window, buffer) = editor.tiled();
    let (text, faces) = (buffer.text(), buffer.highlights()?);
    let line = text.offset_to_point(window.selections.primary().cursor).row;
    let its = text.line_start(line)..text.line_end(line);
    let faint = Some(Highlight::SessionFaint);
    if !faces.runs(its.clone()).any(|(_, face)| face == faint) {
        return None;
    }
    let quiet = |(range, face): (Range<usize>, Option<Highlight>)| {
        let face = if face == faint {
            Some(Highlight::SessionQuiet)
        } else {
            face
        };
        (range.len(), face)
    };
    let mut at_point = faces.clone();
    at_point.replace(its.clone(), faces.runs(its).map(quiet));
    Some(at_point)
}

/// Adds the cells of `lit` that `row`, at frame row `at` of the text area `text`, shows to
/// `rects`: by the cells of its line from where the row starts, as the display model gives
/// them, though the side window cuts a long line rather than wrap it.
fn push_lit(
    rects: &mut Vec<CellRect>,
    lit: &[(usize, Range<usize>)],
    (row, at): (&ScreenRow, usize),
    text: CellRect,
) {
    let from = lit.partition_point(|(line, _)| *line < row.line);
    for (_, columns) in lit[from..].iter().take_while(|(line, _)| *line == row.line) {
        let start = columns.start.max(row.column) - row.column;
        let end = (columns.end.min(row.end_column).saturating_sub(row.column)).min(text.columns);
        if start < end {
            rects.push(CellRect {
                row: at,
                rows: 1,
                column: text.column + start,
                columns: end - start,
            });
        }
    }
}

/// Adds row `at` of the text area `text` to `rects`, as one more row of the last rectangle
/// when it is the row under it.
fn push_row(rects: &mut Vec<CellRect>, text: CellRect, at: usize) {
    match rects.last_mut() {
        Some(last) if last.row + last.rows == at => last.rows += 1,
        _ => rects.push(CellRect {
            row: at,
            rows: 1,
            ..text
        }),
    }
}

#[cfg(test)]
mod tests {
    use oso_core::frame::FrameSize;
    use oso_render::PaneContent;

    use super::*;
    use crate::app::draw::{Cells, with_frame};
    use crate::terminal::hosted::Terminals;

    /// An editor with a file in the tree and `*Spaces*` in the side window, point on its line
    /// `at`, and its bands: lines 3 and 4 the session shown's.
    fn shown(at: usize) -> (Editor, WindowId, SpaceBands) {
        let mut editor = Editor::with_buffer(Buffer::from_text("t", "one\n"));
        editor.set_frame_size(FrameSize {
            rows: 24,
            columns: 100,
        });
        let list = editor.add_internal_buffer("*Spaces*", Mode::Sessions);
        let text = "\n ▸ docs    ⚠  1\n ▾ oso\n   ⚠  x   2m\n      approval\n";
        editor.set_internal_text(list, text);
        let side = editor.show_side_window(list, 44);
        editor.select_window(side);
        let offset = editor.current().1.text().line_start(at);
        editor.current_mut().0.selections = oso_core::selection::SelectionSet::new(offset);
        let bands = SpaceBands {
            shown: vec![3, 4],
            lit: vec![(1, 11..13), (3, 3..5)],
            marks: Vec::new(),
        };
        (editor, side, bands)
    }

    fn filled(editor: &Editor, id: WindowId, bands: &SpaceBands) -> (SpacesFills, Vec<CellRect>) {
        let mut screen = Screen::default();
        editor.screen_of(id, &mut screen);
        let mut band: Vec<CellRect> = editor.current_line_cells(id, &screen).into_iter().collect();
        let mut fills = SpacesFills::default();
        fills.fill((editor, bands), (id, &screen), &mut band);
        (fills, band)
    }

    /// The text's region of window `id`.
    fn region(editor: &Editor, id: WindowId) -> CellRect {
        let windows = editor.frame().windows();
        windows.iter().find(|(w, _)| *w == id).unwrap().1.text
    }

    /// The rows of `rects`, from the top of `text`.
    fn rows(rects: &[CellRect], text: CellRect) -> Vec<usize> {
        let of = |r: &CellRect| r.row - text.row..r.row - text.row + r.rows;
        rects.iter().flat_map(of).collect()
    }

    fn barred(fills: &SpacesFills) -> Vec<usize> {
        let bars = fills.bars.iter().enumerate();
        bars.filter_map(|(row, bar)| bar.map(|_| row)).collect()
    }

    #[test]
    fn selected_the_row_at_point_alone_has_the_bar_and_the_point_s_fill() {
        let (editor, side, bands) = shown(1);
        let text = region(&editor, side);
        let (fills, band) = filled(&editor, side, &bands);
        assert!(band.is_empty(), "the current line's band gives way");
        assert_eq!(rows(&fills.point, text), [1]);
        assert_eq!(barred(&fills), [1]);
        assert_eq!(fills.bars[1], Some(Face::SessionPointBar));
        // The session shown keeps its faint fill, with no bar.
        assert_eq!(rows(&fills.shown, text), [3, 4]);
        // Point on it: both fills, point's drawn over, and the one bar.
        let (editor, side, bands) = shown(3);
        let (fills, _) = filled(&editor, side, &bands);
        assert_eq!(rows(&fills.point, text), [3]);
        assert_eq!(barred(&fills), [3]);
    }

    /// Point's fill is under the floor of the faint text's contrast in some themes (ADR 0354).
    #[test]
    fn what_is_faint_is_quiet_on_the_row_at_point_alone_and_only_while_the_pane_is_selected() {
        let (mut editor, side, bands) = shown(1);
        let list = editor.tiled().0.buffer();
        let text = editor.tiled().1.text().to_string();
        let count = text.find("1\n").unwrap();
        let age = text.find("2m").unwrap();
        let mut faces = Highlights::new(text.len());
        faces.replace(count..count + 1, [(1, Some(Highlight::SessionFaint))]);
        faces.replace(age..age + 2, [(2, Some(Highlight::SessionFaint))]);
        assert!(editor.set_internal_highlights(list, faces).is_none());
        let (faint, quiet) = (Highlight::SessionFaint, Highlight::SessionQuiet);
        let drawn = |editor: &Editor| {
            let (fills, _) = filled(editor, side, &bands);
            let faces = fills.faces(editor.buffer(list).unwrap()).unwrap();
            assert_eq!(faces.len(), text.len());
            [count, age].map(|at| faces.at(at).unwrap())
        };
        assert_eq!(drawn(&editor), [quiet, faint]);
        // A file drawn in the list's place, as beneath a prompt, has its own faces: none.
        let (fills, _) = filled(&editor, side, &bands);
        assert!(fills.faces(&Buffer::from_text("t", &text)).is_none());
        // Point goes, and nothing is written to the list.
        for (line, wanted) in [(3, [faint, quiet]), (2, [faint; 2]), (4, [faint; 2])] {
            let offset = editor.current().1.text().line_start(line);
            editor.current_mut().0.selections = oso_core::selection::SelectionSet::new(offset);
            assert_eq!(drawn(&editor), wanted, "point on line {line}");
        }
        editor.current_mut().0.selections = oso_core::selection::SelectionSet::new(count);
        editor.other_window(1);
        assert_eq!(drawn(&editor), [faint; 2]);
    }

    #[test]
    fn not_selected_the_session_shown_has_the_bar_and_nothing_marks_point() {
        let (mut editor, side, bands) = shown(1);
        editor.other_window(1);
        let text = region(&editor, side);
        let (fills, band) = filled(&editor, side, &bands);
        assert!(band.is_empty() && fills.point.is_empty());
        assert_eq!(rows(&fills.shown, text), [3, 4]);
        assert_eq!(barred(&fills), [3, 4]);
        // Another window draws none of it.
        let tree = editor.window().id();
        let (fills, _) = filled(&editor, tree, &bands);
        assert!(fills.shown.is_empty() && fills.bars.is_empty() && fills.lit.is_empty());
    }

    /// With a room of a few pixels between rows a window shows more rows than it has cells (ADR 0246).
    #[test]
    fn the_last_rows_keep_their_fill_and_their_bar_with_room_between_rows() {
        use oso_core::display_map::Block;
        use oso_core::frame::PixelGrid;
        let (mut editor, side, mut bands) = shown(0);
        editor.set_pixel_grid(PixelGrid::new(10.0, 20.0));
        let list = editor.tiled().0.buffer();
        editor.set_internal_text(list, &" ○  row\n".repeat(60));
        let rooms: Vec<Block> = (0..10)
            .map(|line| Block {
                line,
                height: 4,
                key: 1,
            })
            .collect();
        editor.set_blocks(list, 0..60, &rooms);
        // The rooms take two rows' place: the last line in view is the third from there.
        let last = region(&editor, side).rows - 3;
        bands.shown = vec![last];
        bands.lit = vec![(last, 1..3)];
        editor.other_window(1);
        let (fills, _) = filled(&editor, side, &bands);
        assert_eq!((fills.shown.len(), fills.lit.len()), (1, 1));
        assert_eq!(barred(&fills), [last + rooms.len()]);
    }

    #[test]
    fn the_lit_beat_fills_its_cells_on_their_rows_cut_to_the_window() {
        let (editor, side, mut bands) = shown(2);
        let text = region(&editor, side);
        let (fills, _) = filled(&editor, side, &bands);
        let lit: Vec<_> = (fills.lit.iter())
            .map(|r| (r.row - text.row, r.column - text.column, r.columns, r.rows))
            .collect();
        assert_eq!(lit, [(1, 11, 2, 1), (3, 3, 2, 1)]);
        // Past the window's edge, it is cut; wholly past it, nothing.
        bands.lit = vec![
            (1, text.columns - 1..text.columns + 4),
            (3, text.columns..text.columns + 2),
        ];
        let (fills, _) = filled(&editor, side, &bands);
        assert_eq!(fills.lit.len(), 1);
        assert_eq!(fills.lit[0].columns, 1);
    }

    /// The bar's pane is over the first cell of each of the text's rows, and in a layer of its
    /// own over the text: panes of one layer never overlap (ADR 0057).
    #[test]
    fn the_bar_s_pane_is_over_the_text_s_first_cells_and_overlaps_none_in_its_layer() {
        let (mut editor, side, bands) = shown(1);
        let text = region(&editor, side);
        for selected in [true, false] {
            let terminals = Terminals::default();
            let shows = (&editor, &terminals, &bands, None);
            let cells = &mut Cells::default();
            let (signs, overlaps) = with_frame(shows, None, &[], cells, |panes| {
                let signs = |pane: &&oso_render::Pane<'_>| {
                    matches!(pane.content, PaneContent::Signs(_)) && within(pane.region, text)
                };
                let edges: Vec<CellRect> = panes.iter().filter(signs).map(|p| p.region).collect();
                let pairs = (panes.iter().enumerate())
                    .flat_map(|(at, a)| panes[..at].iter().map(move |b| (a, b)));
                let over = pairs.filter(|(a, b)| a.layer == b.layer && overlap(a.region, b.region));
                (edges, over.map(|(a, b)| (a.id, b.id)).collect::<Vec<_>>())
            });
            assert_eq!(signs, [CellRect { columns: 1, ..text }], "{selected}");
            assert_eq!(overlaps, [], "{selected}");
            editor.other_window(1);
        }
    }

    fn within(a: CellRect, b: CellRect) -> bool {
        a.column >= b.column
            && a.column + a.columns <= b.column + b.columns
            && a.row >= b.row
            && a.row + a.rows <= b.row + b.rows
    }

    fn overlap(a: CellRect, b: CellRect) -> bool {
        a.column < b.column + b.columns
            && b.column < a.column + a.columns
            && a.row < b.row + b.rows
            && b.row < a.row + a.rows
    }
}
