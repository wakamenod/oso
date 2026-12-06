//! `org-indent-mode` through the [`Dispatcher`] (ADR 0237): an Org buffer opens with it as its
//! `#+STARTUP` says, else as `[org] startup-indented` set; the command toggles it; each row is
//! drawn after its line's prefix, the cursor's cell with it, and no text changes. Which prefix
//! each line takes is oso-core's, against Emacs (Org 9.8.10).
//!
//! Must not depend on: `app`, winit, the renderer or the GPU.

use oso_core::buffer::{Buffer, Mode};
use oso_core::editor::{Editor, Status};
use oso_core::frame::{CellRect, cursor_rect};
use oso_core::window::{Screen, ViewSize};

use super::Dispatcher;
use super::motion_tests::text;

/// Shown all, as `content`, Org's view at open, would hide the bodies.
const TEXT: &str = "#+STARTUP: showall\n* A\nbody\n** B\n- item\nx\n";

/// An editor on `text` in Org mode, opened as a file is, with `[org] startup-indented` as
/// `indented` says.
fn opened(text: &str, indented: bool) -> (Dispatcher, Editor) {
    let mut buffer = Buffer::from_text("notes.org", text);
    assert!(buffer.set_mode(Mode::Org));
    let mut editor = Editor::with_buffer(buffer);
    editor.set_view_size(ViewSize::new(10, 60));
    editor.set_org_startup_indented(indented);
    let id = editor.window().buffer();
    editor.org_opened(id);
    (Dispatcher::new(), editor)
}

/// The blank cells each row of the window is drawn after. Each row's columns are read as a
/// frame reads them, which a line's last row, open to its end, once overflowed after a lead.
fn leads(editor: &Editor) -> Vec<usize> {
    let mut screen = Screen::default();
    editor.screen(&mut screen);
    for row in screen.rows() {
        let drawn = screen.drawn(row);
        assert!(drawn.start <= drawn.end, "{row:?}");
        assert_eq!(screen.mark(row), None, "no row here wraps");
    }
    screen.rows().iter().map(|row| screen.lead(row)).collect()
}

fn echo(editor: &Editor) -> String {
    let mut status = Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    status.echo
}

#[test]
fn startup_indent_draws_each_line_after_its_prefix_and_the_command_toggles_it() {
    let doc = format!("#+STARTUP: indent\n{TEXT}");
    let (mut d, mut editor) = opened(&doc, false);
    // A heading of level n after n - 1 cells, its stars shown; other lines after 2n.
    assert_eq!(leads(&editor), [0, 0, 0, 2, 1, 4, 4, 0]);
    let (_, result) = d.run_command(&mut editor, "org-indent-mode", None);
    assert_eq!(result, Ok(()));
    assert_eq!(echo(&editor), "Org-Indent mode disabled in current buffer");
    assert_eq!(leads(&editor), [0; 8]);
    let (_, result) = d.run_command(&mut editor, "org-indent-mode", Some(1));
    assert_eq!(result, Ok(()));
    assert_eq!(echo(&editor), "Org-Indent mode enabled in current buffer");
    assert_eq!(leads(&editor), [0, 0, 0, 2, 1, 4, 4, 0]);
    assert_eq!(text(&editor), doc);
}

#[test]
fn the_setting_decides_unless_startup_says() {
    assert_eq!(leads(&opened(TEXT, false).1), [0; 7]);
    assert_eq!(leads(&opened(TEXT, true).1), [0, 0, 2, 1, 4, 4, 0]);
    let doc = format!("#+STARTUP: noindent\n{TEXT}");
    assert_eq!(leads(&opened(&doc, true).1), [0; 8]);
}

#[test]
fn the_cursor_is_drawn_past_the_prefix() {
    let (mut d, mut editor) = opened(TEXT, true);
    let body = TEXT.find("body").unwrap();
    editor.current_mut().0.selections = oso_core::selection::SelectionSet::new(body + 1);
    let mut screen = Screen::default();
    editor.screen(&mut screen);
    let area = CellRect {
        row: 0,
        column: 0,
        rows: 10,
        columns: 60,
    };
    let point = editor
        .current()
        .1
        .display()
        .offset_to_display_point(body + 1);
    let cell = cursor_rect(area, &screen, point, 1).unwrap();
    assert_eq!((cell.row, cell.column), (2, 3));
    // Off, the same cursor is in the line's second column.
    let (_, result) = d.run_command(&mut editor, "org-indent-mode", Some(0));
    assert_eq!(result, Ok(()));
    editor.screen(&mut screen);
    let cell = cursor_rect(area, &screen, point, 1).unwrap();
    assert_eq!((cell.row, cell.column), (2, 1));
}

#[test]
fn another_mode_has_no_prefixes_and_refuses_the_command() {
    let (mut d, mut editor) = opened(TEXT, true);
    let id = editor.window().buffer();
    assert!(editor.set_buffer_mode(id, Mode::Fundamental));
    assert_eq!(leads(&editor), [0; 7]);
    let (_, result) = d.run_command(&mut editor, "org-indent-mode", None);
    assert!(result.is_err(), "{result:?}");
    // Org mode again opens it as Org does.
    assert!(editor.set_buffer_mode(id, Mode::Org));
    assert_eq!(leads(&editor), [0, 0, 2, 1, 4, 4, 0]);
}

#[test]
fn a_click_in_a_prefix_goes_to_its_lines_start_and_past_it_to_the_cell_under_it() {
    let (_, mut editor) = opened(TEXT, true);
    let id = editor.window().id();
    let body = TEXT.find("body").unwrap();
    // `body` is row 2, after 2 blank cells.
    assert!(editor.click_point(id, 2, 1));
    assert_eq!(editor.window().selections.primary().cursor, body);
    assert!(editor.click_point(id, 2, 4));
    assert_eq!(editor.window().selections.primary().cursor, body + 2);
}
