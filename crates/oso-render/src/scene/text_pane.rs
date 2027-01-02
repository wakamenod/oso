//! What a pane shows of a buffer: its screen rows, each from its own line's column, with the
//! wrap mark on those that continue, a mark on those its window's edges cut, and the lines under
//! their links, the cursor box's cells and a preedit's underlines on each row it takes (ADR
//! 0069, ADR 0100, ADR 0104), its text faded where a server says it is
//! unnecessary (ADR 0138), and where a mark drawn as an image spills into a space (ADR 0231).
//! Each row is drawn at the pixel top and height its screen gives it, and a scaled line's in
//! its own cells, shaped and rasterized by the scaled text system (ADR 0246).
//!
//! Must not depend on: `capture`, `paint` or a font backend.

use std::ops::Range;

use oso_core::frame::{self, CellRect};
use oso_core::motion;
use oso_platform::text::CellMetrics;

use super::bands::fills_cells;
use super::bars;
use super::boxes::{Line, line_under, row_lines};
use super::boxes::{fill_cursor, outline_others, outline_stops};
use super::changes::draw_changes;
use super::cut::{covered_and_cut, draw_cut};
use super::highlight::RowCells;
use super::image_pane::draw_row_pictures;
use super::labels::draw_labels;
use super::looks::{Tint, draw_look_lines, fill_look_backgrounds};
use super::marks::draw_marks;
use super::rules::between;
use super::rules::draw_rules;
use super::{Covered, Draws, Fade, GlyphSource, RowFaces, line_width};
use crate::grid::PlacedGlyph;
use crate::pane::{CursorStyle, Face, Pane, PaneContent, Rules, TextView};
use crate::rows::{Rows, ShapedRow, Store};
use crate::text::{Layout, TextSystems};
use oso_core::window::ScreenRow;

/// A text pane's fills, text, pictures, cursors and labels, over what `draw_behind` drew.
pub(super) fn draw_text_pane<G: GlyphSource>(
    draws: &mut Draws,
    (pane, view): (&Pane<'_>, &TextView<'_>),
    (unscrolled, cursor, hollow, held): (&Layout, Option<CellRect>, bool, usize),
    (metrics, rows): (CellMetrics, (&mut Rows, &mut Store)),
    (systems, glyphs): (&mut TextSystems<'_>, &mut G),
) {
    draw_fills(draws, (view, pane), (unscrolled, cursor), metrics);
    draws.cursor_box = cursor.filter(|_| !hollow);
    let left = view.screen.left();
    let layout = unscrolled.with_left(left).with_bands(pane.bands);
    let mut layout = between(layout, pane.rules, metrics);
    if let Some(cells) = cursor.filter(|_| !hollow) {
        // Glyphs take the box's color only where the box is.
        layout = layout.with_cursor(cells);
    }
    draw_text(draws, view, pane, &layout, rows, systems, glyphs);
    draw_row_pictures(draws, view, unscrolled);
    draw_changes(draws, view.sprites.changes, (unscrolled, view.screen));
    draws.cursor_box = None;
    draws.held -= held;
    // The cursors' boxes are over the lines, in their whole cells.
    outline_stops(draws, view, unscrolled, metrics);
    outline_others(draws, view, unscrolled, metrics);
    underline_preedit(draws, view, &layout);
    if let Some(cells) = cursor {
        fill_cursor(
            draws,
            (unscrolled, Some(view.screen)),
            cells,
            hollow,
            metrics,
        );
    }
    // Over all of it, the cursor box too, and over the rest of the layer (ADR 0116).
    let on = (pane, unscrolled, view.screen);
    draw_labels(draws, view.labels, on, &mut *systems.base, glyphs);
}

/// The frame's cells under the cursor box of `view` in `region`, if it shows.
/// The box covers the whole character under it, two cells for a full-width one
/// (ADR 0026), and goes where a preedit puts it (ADR 0069). None with
/// [`CursorStyle::None`] (ADR 0131).
pub(super) fn cursor_cells(view: &TextView<'_>, region: CellRect) -> Option<CellRect> {
    if view.cursor_style == CursorStyle::None {
        return None;
    }
    let (point, cells) = motion::cursor_box(&view.display, view.cursor, view.preedit);
    frame::cursor_rect(region, view.screen, point, cells)
}

/// The rectangles a pane's preedit underlines take: two on each row of its line, which it
/// may wrap over (ADR 0100).
pub(super) fn preedit_lines(pane: &Pane<'_>) -> usize {
    match &pane.content {
        PaneContent::Text(view) if view.preedit.is_some_and(|preedit| !preedit.is_preview()) => {
            let rows = view.screen.in_view(pane.region.rows).iter();
            2 * rows
                .filter(|row| view.screen.preedit_on(row).is_some())
                .count()
        }
        _ => 0,
    }
}

/// Underlines `view`'s preedit, one line thick, and the segment being converted
/// two lines thick, at the bottom of its font's own line, as macOS text views draw them
/// (ADR 0069); a line of its row's font, a scaled line's on one's (ADR 0246).
pub(super) fn underline_preedit(draws: &mut Draws, view: &TextView<'_>, layout: &Layout) {
    // A completion's preview has no underline (ADR 0238).
    let Some(preedit) = view.preedit.filter(|preedit| !preedit.is_preview()) else {
        return;
    };
    let Some((at, _)) = view.screen.preedit() else {
        return;
    };
    let (all, segment) = preedit.underlines(at.column);
    let screen = view.screen;
    for (index, row) in screen.rows().iter().enumerate() {
        let Some(shown) = screen.preedit_on(row) else {
            continue;
        };
        // Each row underlines the part of the preedit it shows, placed before it is indented.
        let row_layout = layout
            .on_screen_row(screen, row)
            .indented(screen.lead(row))
            .with_left(screen.origin(row));
        let line = line_width(row_layout.metrics());
        let mut underline = |columns: Range<usize>, thickness: f32| {
            let (start, end) = (columns.start.max(shown.start), columns.end.min(shown.end));
            if start >= end {
                return;
            }
            let cells = row_layout.display_cells(index, start, end - start);
            let rect = cells.map(|rect| line_under(rect, row_layout.metrics(), [0.0, thickness]));
            draws.fill(rect, Face::Preedit);
        };
        underline(all.clone(), line);
        if let Some(segment) = segment.clone() {
            underline(segment, 2.0 * line);
        }
    }
}

/// Fills what is behind `view`'s boxes and glyphs, in `layout`, the pane's unscrolled one: its
/// fills back to front, so the text keeps its face, with the pane's lines just over the current
/// line's band (ADR 0170), then the flash, then a server's marks over them and under the glyphs,
/// but in the `cursor`'s cells (ADR 0138). Each on its rows' pixels, as the view's screen places
/// them (ADR 0246).
pub(super) fn draw_fills(
    draws: &mut Draws,
    (view, pane): (&TextView<'_>, &Pane<'_>),
    (layout, cursor): (&Layout, Option<CellRect>),
    metrics: CellMetrics,
) {
    // Only a ruled pane's are looked through.
    let band = (pane.rules != Rules::NONE)
        .then(|| (view.fills.iter()).rposition(|(face, _)| *face == Face::CurrentLine))
        .flatten();
    let (behind, over) = view.fills.split_at(band.map_or(0, |band| band + 1));
    let screen = Some(view.screen);
    let fill = |draws: &mut Draws, fills: &[(Face, &[CellRect])]| {
        for &(face, cells) in fills {
            for cells in cells {
                let rect = layout.cells_px(screen, *cells);
                if bars::is_bar(face) {
                    draws.bar(rect, face, metrics);
                } else if bars::BESIDE.contains(&face) {
                    draws.bar_beside(rect, face, metrics);
                } else {
                    draws.fill(rect, face);
                }
            }
        }
    };
    fill_look_backgrounds(draws, view, layout);
    fill(draws, behind);
    draw_rules(draws, pane, layout, metrics);
    fill(draws, over);
    draw_look_lines(draws, view, layout, metrics);
    if let Some(flash) = view.flash {
        let cells = layout.cells_px(screen, flash.cells);
        draws.fill_faded(cells, Face::Flash, flash.strength);
    }
    draw_marks(draws, &view.marks, (layout, screen, cursor), metrics);
}

/// Starts `rows` on `view`'s buffer as it shows now: its revision, folds, conceals and hints,
/// and how it draws whitespace and sprites. Another buffer's rows go to `store` (ADR 0274).
fn begin_rows(rows: &mut Rows, view: &TextView, store: &mut Store) {
    rows.set_whitespace(view.whitespace);
    rows.set_bold(view.bold);
    rows.set_sprites(&view.sprites);
    rows.begin_buffer((view.buffer, view.revision, view.secret), store);
    rows.set_folds(view.display.fold_revision());
    rows.set_conceals(view.display.conceal_revision());
    rows.set_hints(view.display.hint_revision());
}

/// Draws a window's view of a buffer in `layout`: the rows any pixel of which shows, its plain text
/// in the faces of its highlights (ADR 0111), but where a jump's labels cover it (ADR 0116) or a
/// message's bar stands in its place (ADR 0327), a scaled line's with the scaled text system (ADR
/// 0246).
pub(super) fn draw_text<G: GlyphSource>(
    draws: &mut Draws,
    view: &TextView,
    pane: &Pane<'_>,
    layout: &Layout,
    (rows, store): (&mut Rows, &mut Store),
    systems: &mut TextSystems<'_>,
    glyphs: &mut G,
) {
    let display = &view.display;
    begin_rows(rows, view, store);
    draws.step = view.sprites.step;
    let screen = view.screen;
    // From the window's left column; 0 while wrapped.
    let shaped = layout.shaped_columns();
    // Where the screen was laid out with the preedit, and only there (ADR 0104).
    let preedit = (screen.preedit()).zip(view.preedit);
    // The rows any pixel of which shows (ADR 0246), and the region's cells as many.
    let shown = screen.in_view(pane.region.rows);
    let region = CellRect {
        rows: shown.len(),
        ..pane.region
    };
    // The key of each row, its line and first column shaped (`Rows::view_row_in`).
    let columns_of = |row: &ScreenRow| {
        let limit = screen.text_end(row);
        row.column + shaped.start..row.column.saturating_add(shaped.end).min(limit)
    };
    // A block's rows hold no text: only their background shows (ADR 0250).
    let texts = || shown.iter().filter(|row| row.block.is_none());
    rows.will_draw(texts().map(|row| (row.line, columns_of(row).start)));
    let mut plain = std::mem::take(&mut draws.plain);
    let mut faded = std::mem::take(&mut draws.faded);
    faded.read_cells(view.marks.faded.iter(), region);
    let styles = view.highlights.filter(|_| view.styled && !view.bold);
    if view.highlights.is_some() || !faded.is_empty() || !view.looks.is_empty() {
        plain.read(view, region);
    }
    for (index, row) in shown.iter().enumerate() {
        if row.block.is_some() {
            continue;
        }
        let columns = columns_of(row);
        let (origin, lead) = (screen.origin(row), screen.lead(row));
        let mark = screen
            .mark(row)
            .map(|column| (origin + column).saturating_sub(lead));
        // Where the row's text starts past its window's left edge: its lead, a line's prefix
        // (ADR 0237), and the cells between its origin and its first column (ADR 0165).
        let start = screen.drawn(row).start;
        let indent = lead + start - origin;
        let spliced = preedit
            .filter(|(at, _)| at.0.row == row.line)
            .map(|((at, _), preedit)| (at.column, preedit));
        let line = (row.line, columns);
        let shaped_row = rows.view_row_in(
            display,
            line,
            (mark, Some(index)),
            (spliced, styles),
            (systems.of(row.scaled), row.scaled),
            store,
        );
        // Its cells are where its screen places it, a scaled line's its own (ADR 0246), and
        // its columns count from its first cluster's.
        let row_layout = layout.on_screen_row(view.screen, row);
        let row_layout = row_layout
            .indented(indent)
            .with_left(start - shaped_row.base);
        let frame_row = row_layout.frame_cell(index, 0)[0];
        let faces = (view.highlights)
            .map(|highlights| RowFaces::new(highlights, &shaped_row.clusters, &plain, frame_row));
        let fade = (!faded.is_empty()).then(|| Fade {
            faded: faded.on(frame_row),
            plain: plain.on(frame_row),
            cursor: (draws.cursor_box)
                .filter(|cells| cells.row as i64 == frame_row)
                .map(|cells| cells.column as i64..(cells.column + cells.columns) as i64),
        });
        let tint = Tint::on(view, frame_row, plain.on(frame_row), draws.cursor_box);
        // A mark where the window's edge cuts the row's line (ADR 0104, as amended).
        let at = (row, screen, display, mark.is_some());
        let on = (pane.region, frame_row);
        let (covered, cut) = covered_and_cut(view, at, shaped_row, on, draws.cursor_box);
        let faces = (faces, covered, fade, tint);
        // Links' and struck text's lines as thick as the row's font's (ADR 0246).
        let on = (plain.on(frame_row), row_layout.metrics());
        draw_row_lines(draws, (&row_layout, index), shaped_row, on);
        let system = systems.of(row.scaled);
        if !draws.row((&row_layout, index), shaped_row, faces, system, glyphs) {
            break;
        }
        draw_cut(draws, (layout, at, index), cut, &mut *systems.base, glyphs);
    }
    draws.plain = plain;
    draws.faded = faded;
    if let (Some(first), Some(last)) = (shown.first(), shown.last()) {
        let near = first.line.saturating_sub(shown.len())..=last.line.saturating_add(shown.len());
        rows.evict(shown.len(), near, Some(store));
    }
}

/// Draws the underlines of `shaped`'s links and places and the strikes of its Org text, behind its glyphs,
/// as [`row_lines`] does.
fn draw_row_lines(
    draws: &mut Draws,
    row: (&Layout, usize),
    shaped: &ShapedRow,
    on: (RowCells<'_>, CellMetrics),
) {
    let lines = [
        (shaped.underlines(), Line::Under, Face::SessionLink),
        (shaped.places(), Line::Under, Face::RunPlace),
        (shaped.strikes(), Line::Through, Face::OrgStrike),
    ];
    for (runs, kind, face) in lines {
        if !runs.is_empty() {
            row_lines(draws, row, runs, on, (kind, face));
        }
    }
}

impl Draws {
    /// Lets a mark drawn as `glyph`, at the frame's `row` and `cells` of `shaped`, spill into
    /// the plain space after it that its room takes, larger (ADR 0231), or keeps it to its own
    /// cells. It spills only where the space is in the pane's `columns`, on the background of
    /// the mark's own cell, so none of it is lost on another such as a blink's box, under no
    /// label, and not under the cursor box, which stays whole in sight. The backgrounds are
    /// those `faces` gives; with none, as in rows that are no buffer's, a cell is on the
    /// pane's background unless its face fills it, and a space in the mark's face shares its.
    pub(super) fn spill(
        &self,
        glyph: &mut PlacedGlyph,
        (row, cells): (i64, &Range<i64>),
        (columns, shaped): (&Range<usize>, &ShapedRow),
        (faces, covered): (&mut Option<RowFaces<'_>>, &mut Covered<'_>),
    ) {
        let Some((_, room)) = glyph.key.sprite() else {
            return;
        };
        if room <= glyph.cells {
            return;
        }
        let spill = cells.end..cells.start + i64::from(room);
        let shows = glyph.column + room as usize <= columns.end;
        let at = glyph.column + glyph.cells as usize;
        let mut same_ground = || match faces.as_mut() {
            Some(faces) => {
                let space = faces.face(at, spill.clone());
                self.theme.background(space) == self.theme.background(glyph.face)
            }
            None => {
                let graphemes = shaped.graphemes();
                let next = graphemes.partition_point(|grapheme| grapheme.column < at);
                graphemes.get(next).is_some_and(|space| {
                    space.face == glyph.face
                        || !(fills_cells(space.face) || fills_cells(glyph.face))
                })
            }
        };
        let cursor = self.cursor_box.is_some_and(|cursor| {
            let rows = cursor.row as i64..(cursor.row + cursor.rows.max(1)) as i64;
            let columns = cursor.column as i64..(cursor.column + cursor.columns.max(1)) as i64;
            rows.contains(&row) && columns.start < spill.end && spill.start < columns.end
        });
        if shows && !cursor && same_ground() && !covered.any(&spill) {
            glyph.cells = room;
        } else {
            glyph.key = glyph.key.with_cells(glyph.cells);
        }
    }
}
