//! Tests of the bar on a float's selected row (ADR 0076, ADR 0088): across the panel, but
//! beside a preview only as far as the column that divides the list from it, so that it marks
//! no line of the preview; and of a prompt's default, shown at the answer's end while nothing
//! is typed or said there (ADR 0315); and that the text grid's snapshots draw a list where the app
//! does.
//!
//! Must not depend on: the window system, the renderer or the GPU; these build regions in
//! memory.

use oso_core::buffer::{Buffer, Replacement};
use oso_core::complete::Candidate;
use oso_core::editor::{CompletionStyle, Editor};
use oso_core::frame::{CellRect, FloatRegions};
use oso_core::minibuffer::Kind;
use oso_core::window::{Screen, ViewSize};
use oso_render::{Face, PaneContent};

use super::{Parts, bar, list_panes, shown_default};
use crate::dispatch::grid_tests::float_rows;

fn rect(row: usize, column: usize, rows: usize, columns: usize) -> CellRect {
    CellRect {
        row,
        column,
        rows,
        columns,
    }
}

/// A float at column 10, 60 wide, whose candidates' rows are 4 to 13, with a preview right of
/// the divider at column 33 if `preview`.
fn regions(preview: bool) -> FloatRegions {
    let (list, preview) = if preview {
        (rect(4, 12, 10, 21), rect(4, 34, 10, 34))
    } else {
        (rect(4, 12, 10, 56), rect(4, 12, 0, 0))
    };
    FloatRegions {
        outer: rect(1, 10, 14, 60),
        inner: rect(2, 12, 12, 56),
        gap: true,
        candidates: list,
        preview,
        shift: 0,
    }
}

#[test]
fn a_selected_candidate_s_bar_goes_across_the_panel_with_no_preview() {
    assert_eq!(bar(&regions(false), 7, true), rect(7, 10, 1, 60));
}

#[test]
fn beside_a_preview_the_bar_ends_at_the_column_that_divides_them() {
    let regions = regions(true);
    let bar = bar(&regions, 7, true);
    assert_eq!(bar, rect(7, 10, 1, 23));
    // The divider is the preview's column less one: the bar takes no cell of the preview.
    assert_eq!(bar.column + bar.columns, regions.preview.column - 1);
}

#[test]
fn the_answer_s_row_keeps_its_bar_across_the_panel_above_a_preview() {
    assert_eq!(bar(&regions(true), 2, false), rect(2, 10, 1, 60));
}

fn prompting(columns: usize, default: &str) -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", ""));
    editor.set_view_size(ViewSize::new(30, columns));
    let prompt = (editor.open_prompt("Say: ", Kind::Text { history: None })).unwrap();
    editor.offer_prompt_default(prompt, default);
    editor
}

#[test]
fn a_default_takes_the_answer_s_end_while_nothing_is_typed() {
    let mut editor = prompting(120, "hello");
    let input = editor.prompt_layout().unwrap().input;
    let (text, at) = shown_default(&editor, editor.prompt_layout().unwrap()).unwrap();
    assert_eq!(text, "hello");
    // ` hello ↵` at the end of the answer's row.
    assert_eq!(at.columns, 8);
    assert_eq!(at.column + at.columns, input.column + input.columns);
    assert_eq!((at.row, at.rows), (input.row, 1));
    let buffer = editor.prompt().unwrap().buffer();
    let edit = Replacement {
        range: 0..0,
        text: "h",
    };
    editor.apply_edits(buffer, &[edit]).unwrap();
    assert!(shown_default(&editor, editor.prompt_layout().unwrap()).is_none());
}

#[test]
fn a_message_takes_the_default_s_place() {
    let mut editor = prompting(120, "hello");
    editor.prompt_says("No match");
    assert!(shown_default(&editor, editor.prompt_layout().unwrap()).is_none());
}

#[test]
fn a_long_default_leaves_the_answer_eight_columns() {
    let editor = prompting(60, &"x".repeat(200));
    let input = editor.prompt_layout().unwrap().input;
    let (_, at) = shown_default(&editor, editor.prompt_layout().unwrap()).unwrap();
    assert_eq!(at.columns, input.columns - 8);
}

/// The text grid lays a list out in code of its own: its snapshots say what the app draws only
/// while both put the same text in the same cells, at every width.
#[test]
fn the_text_grid_draws_a_list_s_rows_and_count_where_the_app_does() {
    let items: std::sync::Arc<[Candidate]> = std::sync::Arc::from([
        Candidate::new("save-buffer", "C-x C-s", "Save the buffer to its file"),
        Candidate::new(
            "save-some-buffers",
            "",
            "Ask about each buffer with changes",
        ),
        Candidate::new("undo", "C-z", ""),
        Candidate::new("beacon-mode", "C-c t b", "Toggle the flash after a jump"),
    ]);
    for columns in 24..=120 {
        let mut editor = Editor::with_buffer(Buffer::from_text("t", ""));
        editor.set_view_size(ViewSize::new(30, columns));
        let rows = std::sync::Arc::clone(&items);
        editor.open_completion("M-x ", "commands", rows).unwrap();
        let outer = editor.prompt_layout().unwrap().regions.outer;
        let grid: Vec<Vec<char>> = (float_rows(&editor).iter())
            .map(|row| row.chars().collect())
            .collect();
        let parts = Parts::of(&editor, &Screen::default()).unwrap();
        let spans = parts.spans(true);
        let (lines, mut panes) = (spans.lines(), Vec::new());
        list_panes(&parts, &lines, &mut panes);
        assert!(panes.len() == 2 || columns < 40, "{columns} columns");
        for pane in &panes {
            let drawn = match &pane.content {
                PaneContent::Lines(lines) => *lines,
                PaneContent::MarkedLines(marked) => marked.lines,
                _ => panic!("a list is lines"),
            };
            for (index, line) in drawn.iter().enumerate().take(pane.region.rows) {
                let text: String = line.iter().map(|span| span.text).collect();
                // The grid's first character of a row is the float's edge.
                let from = pane.region.column - outer.column + 1;
                let row = &grid[pane.region.row - outer.row + index];
                let cells: String = row[from..from + pane.region.columns].iter().collect();
                assert_eq!(text.trim_end(), cells.trim_end(), "{columns} columns");
            }
        }
    }
}

/// The count is faint, but not on the selected row's fill, where faint text is under its floor
/// (ADR 0076, ADR 0354).
#[test]
fn a_list_s_count_is_faint_only_off_the_selected_row() {
    let style = CompletionStyle {
        takes_input: true,
        ..CompletionStyle::default()
    };
    let items: std::sync::Arc<[Candidate]> = std::sync::Arc::from([Candidate::new("main", "", "")]);
    let mut editor = Editor::with_buffer(Buffer::from_text("t", ""));
    editor.set_view_size(ViewSize::new(30, 80));
    (editor.open_completion_as("Branch: ", "branches", items, style)).unwrap();
    // Back from the first row is what is typed.
    for (by, face) in [(0, Face::CompletionCount), (-1, Face::CompletionAnnotation)] {
        editor.move_completion(by).unwrap();
        let parts = Parts::of(&editor, &Screen::default()).unwrap();
        let (candidates, _) = parts.list.as_ref().unwrap();
        assert_eq!(candidates.on_input(), by < 0);
        assert_eq!(parts.list_spans(true).2[0].face, face, "{by}");
    }
}

/// A list's selected row has a bar at its left; a date prompt's day has the plain band (ADR 0076).
#[test]
fn a_list_s_selected_row_has_a_bar_and_a_date_s_day_has_none() {
    let barred = |editor: &Editor| {
        let parts = Parts::of(editor, &Screen::default()).unwrap();
        super::inside::of_parts(editor, &parts, false).selected_bar
    };
    let mut editor = Editor::with_buffer(Buffer::from_text("t", ""));
    editor.set_view_size(ViewSize::new(30, 80));
    let items: std::sync::Arc<[Candidate]> = std::sync::Arc::from([Candidate::new("main", "", "")]);
    editor
        .open_completion("Branch: ", "branches", items)
        .unwrap();
    assert!(barred(&editor));
    let today = oso_core::date::Date::new(2026, 12, 3).unwrap();
    let mut editor = Editor::with_buffer(Buffer::from_text("t", ""));
    editor.set_view_size(ViewSize::new(30, 80));
    editor.open_date_prompt("Date: ", today, today).unwrap();
    assert!(!barred(&editor));
}
