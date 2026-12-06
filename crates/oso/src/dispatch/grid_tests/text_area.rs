//! A tiled window's rows in a text-grid snapshot (ADR 0045, ADR 0112): each row, then the
//! lines that mark its cells, the fills behind it, a jump's labels, a language server's
//! diagnostics and a preedit's underline.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU; these run on every OS with no
//! window.

use std::ops::Range;

use oso_core::diagnostic::Severity;
use oso_core::display_map::Preedit;
use oso_core::editor::{DiagnosticCells, Editor, Gutter, JumpCells, ReviewCells};
use oso_core::frame::{self, CellRect, WindowRegions};
use oso_core::motion;
use oso_core::window::{Screen, WindowId};

use super::rows::{Style, blank_row, draw_row, screen_row};

/// The gutter's text before each row in view, then `┆`, and the blank that stands for it
/// before a line of marks: nothing with line numbers off and no sign column (ADR 0097). The
/// sign column, while a server follows the buffer, is the gutter's first cell: `E`, `W` or `I`
/// for its bar's severity, or a blank (ADR 0138).
fn gutter_rows(
    editor: &Editor,
    (id, columns): (WindowId, usize),
    screen: &Screen,
    rows: usize,
) -> (Vec<String>, String) {
    if columns == 0 {
        return (vec![String::new(); rows], String::new());
    }
    let mut gutter = Gutter::default();
    editor.drawn_gutter_into(id, screen, &mut gutter);
    let signs = gutter.signs();
    let numbers = columns - usize::from(!signs.is_empty());
    let mut shown: Vec<String> = gutter
        .rows()
        .enumerate()
        .map(|(index, (text, _))| {
            let sign = match signs.get(index) {
                None => "",
                Some(Some(Severity::Error)) => "E",
                Some(Some(Severity::Warning)) => "W",
                Some(Some(Severity::Information)) => "I",
                Some(_) => " ",
            };
            format!("{sign}{text:<numbers$}┆")
        })
        .collect();
    shown.resize(rows, format!("{}┆", " ".repeat(columns)));
    (shown, " ".repeat(columns + 1))
}

/// The rows of the tiled window `id`, as `screen` holds them ([`Editor::screen_of`]), each
/// ended by `┃` while it has a divider at its right. In a window that is not selected, or
/// beneath a prompt, the cursor is hollow and no preedit shows.
pub(super) fn draw_text_area(
    editor: &Editor,
    (id, regions): (WindowId, &WindowRegions),
    screen: &Screen,
    flash: Option<CellRect>,
    lines: &mut Vec<String>,
) {
    let area = regions.text;
    let (gutter, pad) = gutter_rows(editor, (id, regions.gutter.columns), screen, area.rows);
    let divider = if regions.divider.is_some() { "┃" } else { "" };
    // The stand-in `C-x b` previews behind its float draws its rows alone, a buffer's or a
    // file's lines read for `C-M-n` (ADR 0232, ADR 0233).
    let behind = editor.window_behind() == Some(id);
    let (display, point) = if let Some((display, _, _, cursor)) = editor.drawn_excerpt(id) {
        let point = display.offset_to_display_point(cursor);
        (display, point)
    } else if let Some((display, _, _, _, point)) = editor.drawn_insertion(id) {
        // `M-y`'s entry put in the window's buffer (ADR 0233, PR F).
        (display, point)
    } else {
        let Some((window, buffer, _)) = editor.drawn_window(id) else {
            return;
        };
        let display = buffer.display();
        let point = window.cursor_point(&display);
        (display, point)
    };
    let mark = if id == editor.window().id() { '^' } else { 'o' };
    // Or the completion popup's preview, drawn as a preedit is (ADR 0238).
    let preedit = (editor.preedit())
        .or_else(|| editor.completion_preview())
        .filter(|_| screen.preedit().is_some());
    // Where it starts: before the word a preview is drawn over.
    let splice_at = screen.preedit().map_or(point.column, |(at, _)| at.column);
    // The cursor box as the renderer draws it.
    let (place, cells) = motion::cursor_box(&display, point, preedit);
    let cursor = frame::cursor_rect(area, screen, place, cells);
    let mut others = Vec::new();
    let mut diagnostics = DiagnosticCells::default();
    let (fills, jump) = if behind {
        // `M-y`'s entry put in, in the region's face (ADR 0233, PR F).
        let mut inserted = Vec::new();
        editor.insertion_cells(id, screen, &mut inserted);
        (vec![(inserted, '*')], JumpCells::default())
    } else {
        editor.other_cursor_cells(id, screen, &mut others);
        editor.diagnostic_cells(id, screen, &mut diagnostics);
        fills_of(editor, (id, screen), flash)
    };
    let whitespace = editor.visual_aids().whitespace;
    for (index, gutter) in gutter.iter().enumerate() {
        let row = screen_row(screen, index, area.columns);
        let cursor = cursor
            .filter(|cells| cells.row == area.row + index)
            .map_or(0..0, |cells| {
                let start = cells.column - area.column;
                start..start + cells.columns
            });
        let spliced = preedit
            .filter(|_| row.as_ref().is_some_and(|row| row.line == point.row))
            .map(|preedit| (splice_at, preedit));
        let style = Style {
            cursor: mark,
            whitespace,
        };
        let (text, mut marks) = match &row {
            Some(row) => draw_row(&display, row, cursor, spliced, style),
            None => blank_row(area.columns),
        };
        for cells in others.iter().filter(|cells| cells.row == area.row + index) {
            let start = cells.column - area.column;
            marks[start..start + cells.columns].fill('.');
        }
        lines.push(format!("│{gutter}{text}│{divider}"));
        if marks.iter().any(|&mark| mark != ' ') {
            let marks: String = marks.into_iter().collect();
            lines.push(format!(":{pad}{marks}:"));
        }
        draw_fills(&fills, &jump, (area, index), pad.as_str(), lines);
        draw_diagnostics(&diagnostics, (area, index), pad.as_str(), lines);
        let on_row = screen
            .rows()
            .get(index)
            .and_then(|row| Some((row, screen.preedit_on(row)?)));
        // A preview has no underline.
        let underlined = spliced.filter(|(_, preedit)| !preedit.is_preview());
        if let (Some((at, preedit)), Some((shown, columns))) = (underlined, on_row) {
            let line = underline(at, preedit, (screen.origin(shown), columns), area.columns);
            if line.contains(['-', '=']) {
                lines.push(format!("_{pad}{}", &line['_'.len_utf8()..]));
            }
        }
    }
}

/// The cells the window `id` fills behind its text, each list with its mark, in the renderer's
/// order, so that a region shows over a match, and both over the band, and a jump's cells.
fn fills_of(
    editor: &Editor,
    (id, screen): (WindowId, &Screen),
    flash: Option<CellRect>,
) -> (Vec<(Vec<CellRect>, char)>, JumpCells) {
    let mut region = Vec::new();
    editor.region_cells(id, screen, &mut region);
    // A frame finds the matches in view within a few milliseconds of the clock, so a busy
    // machine can draw fewer: the fullest of a few tries is what an idle frame draws, as a frame
    // cut short is only ever a part of it.
    let mut found = oso_core::editor::MatchCells::default();
    for _ in 0..8 {
        let mut tried = oso_core::editor::MatchCells::default();
        editor.isearch_cells(id, screen, &mut tried);
        if tried.others.len() + tried.current.len() > found.others.len() + found.current.len() {
            found = tried;
        }
    }
    let mut jump = JumpCells::default();
    editor.jump_cells(id, screen, &mut jump);
    let mut trailing = Vec::new();
    editor.trailing_cells(id, screen, &mut trailing);
    let mut review = ReviewCells::default();
    editor.review_cells(id, screen, &mut review);
    let band = editor.current_line_cells(id, screen);
    let fills = vec![
        (band.into_iter().collect(), 'l'),
        (review.added, 'a'),
        (review.removed, 'r'),
        (review.changed, 'm'),
        (review.current_added, 'G'),
        (review.current_removed, 'D'),
        (review.current_changed, 'M'),
        (review.refine_added, 'A'),
        (review.refine_removed, 'R'),
        (review.headers, 'h'),
        (review.cards, 'c'),
        (trailing, 't'),
        (found.current, '#'),
        (found.others, '~'),
        (jump.matches.clone(), '~'),
        (region, '*'),
        (flash.into_iter().collect(), 'f'),
    ];
    (fills, jump)
}

/// The line between `+` that marks the cells of `fills` on the area's row `index`, each over
/// the ones before it, then a jump's labels over them all, as the renderer draws them, and the
/// line between `@` with the labels' keys.
fn draw_fills(
    fills: &[(Vec<CellRect>, char)],
    jump: &JumpCells,
    (area, index): (CellRect, usize),
    pad: &str,
    lines: &mut Vec<String>,
) {
    let mut marks = vec![' '; area.columns];
    for (cells, mark) in fills {
        let mark = *mark;
        // A list may join rows that follow each other into one rectangle, as a review's do.
        let row = area.row + index;
        for cells in cells
            .iter()
            .filter(|cells| (cells.row..cells.row + cells.rows).contains(&row))
        {
            let start = cells.column - area.column;
            marks[start..start + cells.columns].fill(mark);
        }
    }
    let keys = draw_labels(jump, area, index, &mut marks);
    if marks.iter().any(|&mark| mark != ' ') {
        lines.push(format!("+{pad}{}+", marks.into_iter().collect::<String>()));
    }
    if let Some(keys) = keys {
        lines.push(format!("@{pad}{keys}@"));
    }
}

/// The lines that mark the diagnostics' cells on the area's row `index`, as the renderer draws
/// them (ADR 0138): one between `%` with `E`, `W` and `I` under the cells of each severity's
/// wavy line, in lower case where the text is faded too, and `u` where it is only faded; and
/// one between `$` with `s` under struck cells.
fn draw_diagnostics(
    found: &DiagnosticCells,
    (area, index): (CellRect, usize),
    pad: &str,
    lines: &mut Vec<String>,
) {
    let row = area.row + index;
    let on_row = |cells: &[CellRect]| -> Vec<Range<usize>> {
        cells
            .iter()
            .filter(|cells| (cells.row..cells.row + cells.rows).contains(&row))
            .map(|cells| {
                let start = cells.column - area.column;
                start..start + cells.columns
            })
            .collect()
    };
    let mut marks = vec![' '; area.columns];
    for (cells, mark) in [
        (&found.information, 'I'),
        (&found.warning, 'W'),
        (&found.error, 'E'),
    ] {
        for columns in on_row(cells) {
            marks[columns].fill(mark);
        }
    }
    for columns in on_row(&found.unnecessary) {
        for mark in &mut marks[columns] {
            *mark = if *mark == ' ' {
                'u'
            } else {
                mark.to_ascii_lowercase()
            };
        }
    }
    if marks.iter().any(|&mark| mark != ' ') {
        lines.push(format!("%{pad}{}%", marks.into_iter().collect::<String>()));
    }
    let mut struck = vec![' '; area.columns];
    for columns in on_row(&found.deprecated) {
        struck[columns].fill('s');
    }
    if struck.iter().any(|&mark| mark != ' ') {
        lines.push(format!("${pad}{}$", struck.into_iter().collect::<String>()));
    }
}

/// The labels of `jump` on the area's row `index`: `J` in `marks` under each label's first
/// key and `j` under the keys after it, as their two faces, and the keys at their cells, if
/// the row has a label.
fn draw_labels(
    jump: &JumpCells,
    area: CellRect,
    index: usize,
    marks: &mut [char],
) -> Option<String> {
    let mut keys = vec![' '; area.columns];
    let on_row = jump
        .labels
        .iter()
        .filter(|label| label.cells.row == area.row + index);
    let mut any = false;
    for label in on_row {
        let start = label.cells.column - area.column;
        let cells = start..start + label.cells.columns;
        for (column, key) in cells.clone().zip(jump.text[label.keys.clone()].chars()) {
            keys[column] = key;
        }
        marks[cells].fill('j');
        marks[start] = 'J';
        any = true;
    }
    any.then(|| keys.into_iter().collect())
}

/// The line under a row with `preedit` at column `at`: `-` under its cells and `=`
/// under the segment being converted, as the renderer's thin and thick underlines, in the
/// row's `shown` columns of its line, from `left` at the area's edge.
fn underline(
    at: usize,
    preedit: &Preedit,
    (left, shown): (usize, Range<usize>),
    columns: usize,
) -> String {
    let mut marks = vec![' '; columns];
    let mut mark = |cells: Range<usize>, mark: char| {
        for column in cells.filter(|column| shown.contains(column)) {
            if let Some(cell) = column.checked_sub(left).and_then(|i| marks.get_mut(i)) {
                *cell = mark;
            }
        }
    };
    let (all, segment) = preedit.underlines(at);
    mark(all, '-');
    if let Some(segment) = segment {
        mark(segment, '=');
    }
    format!("_{}_", marks.into_iter().collect::<String>())
}
