//! Tests of lines drawn at a scale in a window (ADR 0246, PR 6): a scaled line's rows are as
//! tall as a scaled cell and hold fewer of its wider cells, a click finds its cell by the
//! pixel across, a goal column crosses lines of the two kinds by its pixels, and the input
//! method's rectangle is the scaled cell's.
//!
//! Must not depend on: `command` or `keymap`; these run on the editor alone.

use crate::buffer::Buffer;
use crate::editor::Editor;
use crate::editor::wrap_tests::settle;
use crate::frame::{FrameSize, PixelGrid, PixelRect};
use crate::motion;
use crate::selection::{Goal, SelectionSet};
use crate::window::Screen;

/// Cells 10 × 20 px, a scaled line's 12 × 24, in a frame 40 columns wide: a scaled line's row
/// holds 33 of its cells.
fn editor(text: &str) -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_text("notes.org", text));
    editor.set_frame_size(FrameSize {
        rows: 12,
        columns: 40,
    });
    editor.set_pixel_grid(PixelGrid::new(10.0, 20.0).with_scaled(12.0, 24.0));
    let id = editor.window().buffer();
    editor.set_scaled_lines(id, Some(crate::display_map::Headings::Org));
    editor
}

fn screen(editor: &Editor) -> Screen {
    let mut screen = Screen::default();
    editor.screen_of(editor.window().id(), &mut screen);
    screen
}

fn cursor(editor: &Editor) -> usize {
    editor.window().selections.primary().cursor
}

#[test]
fn a_scaled_lines_row_is_as_tall_as_a_scaled_cell_and_holds_fewer_cells() {
    let editor = editor("a\n* head\nbody\n");
    let screen = screen(&editor);
    let rows = &screen.rows()[..3];
    let placed: Vec<(u32, u32, bool)> = rows.iter().map(|r| (r.top, r.height, r.scaled)).collect();
    assert_eq!(placed, [(0, 20, false), (20, 24, true), (44, 20, false)]);
    let columns = screen.columns();
    assert_eq!(screen.row_columns(&rows[1]), columns * 10 / 12);
    assert_eq!(screen.row_columns(&rows[0]), columns);
}

#[test]
fn a_scaled_line_wraps_at_its_own_width() {
    let heading = format!("* {}", "word ".repeat(12));
    let mut editor = editor(&format!("{heading}\n{}\n", "word ".repeat(12)));
    let buffer = editor.window().buffer();
    assert!(editor.set_wraps(buffer, true));
    settle(&mut editor);
    let screen = screen(&editor);
    let rows = screen.rows();
    let scaled = screen.row_columns(&rows[0]);
    assert!(rows[0].scaled && rows[0].continues);
    assert!(
        rows[1].column < scaled,
        "its first row holds no more than its cells"
    );
    let body = rows.iter().position(|row| !row.scaled).unwrap();
    assert!(
        rows[body + 1].column > rows[1].column,
        "a line of the base cells holds more in a row"
    );
}

#[test]
fn a_click_on_a_scaled_line_finds_the_cell_under_its_pixel() {
    let mut editor = editor("abcdefgh\n* abcdefgh\n");
    let id = editor.window().id();
    // x 41: the fifth base cell, the fourth scaled cell.
    assert!(editor.click_point(id, 7, 41));
    assert_eq!(cursor(&editor), 4);
    assert!(editor.click_point(id, 20 + 7, 41));
    assert_eq!(cursor(&editor), 9 + 3);
}

#[test]
fn a_goal_crosses_lines_of_the_two_kinds_by_its_pixels() {
    let mut editor = editor("abcdefghijkl\n* abcdefghijkl\nabcdefghijkl\n");
    let widths = editor.cell_widths();
    assert_eq!(widths, [10, 12]);
    let line = |editor: &Editor| {
        let window = editor.window();
        let display = editor.current().1.display();
        display.offset_to_display_point(window.selections.primary().cursor)
    };
    editor.current_mut().0.selections = SelectionSet::new(6);
    let down = |editor: &mut Editor, n| {
        let (window, buffer) = editor.current_mut();
        let display = buffer.display();
        let _ = window
            .selections
            .update(|selection| motion::move_lines(&display, selection, n, widths));
    };
    down(&mut editor, 1);
    // Column 6 is 60 px: the fifth scaled cell, column 5.
    assert_eq!((line(&editor).row, line(&editor).column), (1, 5));
    down(&mut editor, 1);
    assert_eq!(line(&editor).column, 6, "the goal kept its pixels");
    // Taken on the scaled line, column 5 is 60 px: the seventh base cell, column 6.
    editor.current_mut().0.selections = SelectionSet::new(13 + 5);
    down(&mut editor, 1);
    assert_eq!(line(&editor).column, 6);
    assert_eq!(
        editor.window().selections.primary().goal,
        Some(Goal::Scaled(5))
    );
}

#[test]
fn the_input_methods_rectangle_on_a_scaled_line_is_its_cells() {
    let mut editor = editor("a\n* head\n");
    editor.current_mut().0.selections = SelectionSet::new(2 + 3);
    let grid = PixelGrid::new(10.0, 20.0).with_scaled(12.0, 24.0);
    let area = editor.cursor_area(grid).expect("in view");
    let region = editor.selected_region();
    let left = grid.rect(region).x;
    let top = grid.rect(region).y;
    assert_eq!(
        area,
        PixelRect {
            x: left + 3.0 * 12.0,
            y: top + 20.0,
            width: 12.0,
            height: 24.0,
        }
    );
}

/// An editor on Markdown text `text`, opened as a file opens, in the frame [`editor`] gives.
fn markdown(text: &str) -> (Editor, crate::buffer::BufferId) {
    let mut buffer = Buffer::from_text("README.md", text);
    assert!(buffer.set_mode(crate::buffer::Mode::Markdown));
    let mut editor = Editor::with_buffer(buffer);
    editor.set_frame_size(FrameSize {
        rows: 12,
        columns: 40,
    });
    editor.set_pixel_grid(PixelGrid::new(10.0, 20.0).with_scaled(12.0, 24.0));
    let id = editor.window().buffer();
    editor.org_opened(id);
    (editor, id)
}

/// Each row on the screen: its top, its height and whether it is scaled.
fn placed(editor: &Editor) -> Vec<(u32, u32, bool)> {
    let screen = screen(editor);
    screen
        .rows()
        .iter()
        .map(|r| (r.top, r.height, r.scaled))
        .collect()
}

#[test]
fn a_markdown_buffer_scales_its_level_one_headings_from_its_open_to_another_mode() {
    let text = "# Title\n## Two\n```sh\n# comment\n```\nOver\n===\n";
    let (mut editor, id) = markdown(text);
    let rows = placed(&editor);
    let scaled: Vec<bool> = rows[..7].iter().map(|row| row.2).collect();
    assert_eq!(scaled, [true, false, false, false, false, true, false]);
    assert_eq!(rows[0].1, 24);
    // A fence typed over them takes the first into code in the same edit, as a fresh open of
    // the text has it.
    let fence = crate::buffer::Replacement {
        range: 0..0,
        text: "```\n",
    };
    editor.apply_edits(id, &[fence]).unwrap();
    let typed = format!("```\n{text}");
    assert_eq!(placed(&editor), placed(&markdown(&typed).0));
    assert!(!placed(&editor)[1].2, "in code");
    // Another mode draws none at the scale.
    assert!(editor.set_buffer_mode(id, crate::buffer::Mode::Fundamental));
    assert!(placed(&editor).iter().all(|row| !row.2));
    assert!(editor.set_buffer_mode(id, crate::buffer::Mode::Markdown));
    assert!(placed(&editor)[6].2, "and back in Markdown");
}
