//! Tests of the band behind Org's blocks (ADR 0228, step 13) and Markdown's fenced code
//! (ADR 0351): which rows, from which column, with a prefix, wrapped, scrolled, through edits,
//! and in other modes.
//!
//! Must not depend on: the host or a window system.

use crate::buffer::{Buffer, Mode};
use crate::editor::Editor;
use crate::editor::edit_tests::edit;
use crate::frame::{CellRect, FrameSize};

/// An editor on Org text `text`, opened as Org opens it, 40 columns wide.
fn opened(text: &str) -> Editor {
    let mut buffer = Buffer::from_text("notes.org", text);
    assert!(buffer.set_mode(Mode::Org));
    let mut editor = Editor::with_buffer(buffer);
    editor.set_frame_size(FrameSize {
        rows: 20,
        columns: 40,
    });
    editor.settle_org_startup();
    let id = editor.window().buffer();
    editor.org_opened(id);
    editor
}

/// An editor on Markdown text `text`, 40 columns wide.
fn markdown(text: &str) -> Editor {
    let mut buffer = Buffer::from_text("notes.md", text);
    assert!(buffer.set_mode(Mode::Markdown));
    let mut editor = Editor::with_buffer(buffer);
    editor.set_frame_size(FrameSize {
        rows: 20,
        columns: 40,
    });
    let id = editor.window().buffer();
    editor.org_opened(id);
    editor
}

/// The rows of the band in the selected window.
fn rows(editor: &Editor) -> Vec<usize> {
    band(editor).into_iter().map(|(row, _, _)| row).collect()
}

/// The band's cells in the selected window, each its row, column and width.
fn band(editor: &Editor) -> Vec<(usize, usize, usize)> {
    let mut cells = Vec::new();
    let id = editor.window().id();
    editor.block_band_cells(id, &editor.screen_now(), &mut cells);
    cells
        .iter()
        .map(|cell: &CellRect| {
            assert_eq!(cell.rows, 1);
            (cell.row, cell.column, cell.columns)
        })
        .collect()
}

#[test]
fn a_blocks_lines_from_first_to_last_take_the_band_to_the_edge_and_a_quote_none() {
    let text = "#+STARTUP: showeverything\n* H\n#+begin_src sh\necho\n#+end_src\n#+begin_quote\nq\n#+end_quote\n\
                #+begin_example\nx\n#+end_example\nafter\n";
    let editor = opened(text);
    let full = |row| (row, 0, 40);
    assert_eq!(
        band(&editor),
        [full(2), full(3), full(4), full(8), full(9), full(10)]
    );
}

#[test]
fn the_band_starts_past_the_prefix_and_covers_each_row_of_a_wrapped_line() {
    let long = "y".repeat(50);
    let text =
        format!("#+STARTUP: indent showeverything\n* H\n#+begin_src sh\n{long}\n#+end_src\n");
    let mut editor = opened(&text);
    let id = editor.window().buffer();
    editor.set_wraps(id, true);
    crate::editor::wrap_tests::settle(&mut editor);
    let cells = band(&editor);
    // Under a level-1 heading, org-indent's prefix is 2 cells, its rows' rest prefix too.
    assert!(
        cells
            .iter()
            .all(|&(_, column, columns)| column == 2 && columns == 38),
        "{cells:?}"
    );
    let rows: Vec<usize> = cells.iter().map(|&(row, _, _)| row).collect();
    assert_eq!(
        rows.len(),
        4,
        "the begin line, two rows of the long one, the end line: {rows:?}"
    );
}

#[test]
fn a_window_on_another_mode_has_no_band() {
    let mut editor = opened("#+begin_src\nx\n#+end_src\n");
    assert_eq!(band(&editor).len(), 3);
    let id = editor.window().buffer();
    assert!(editor.buffer_mut(id).unwrap().set_mode(Mode::Fundamental));
    editor.org_opened(id);
    assert!(band(&editor).is_empty());
}

#[test]
fn fenced_codes_lines_from_fence_to_fence_take_the_band_to_the_edge() {
    let editor = markdown("# H\n\n```sh\necho\n\n```\nafter\n  ~~~\nx\n  ~~~\n");
    let full = |row| (row, 0, 40);
    assert_eq!(band(&editor), [2, 3, 4, 5, 7, 8, 9].map(full));
}

#[test]
fn a_fence_has_no_band_until_another_closes_it_and_none_again_without_it() {
    let mut editor = markdown("a\n```\nb\n\nc\n");
    assert!(rows(&editor).is_empty());
    let id = editor.window().buffer();
    let end = "a\n```\nb\n".len();
    editor.apply_edits(id, &[edit(end..end, "```")]).unwrap();
    assert_eq!(rows(&editor), [1, 2, 3]);
    editor.undo().unwrap();
    assert!(rows(&editor).is_empty());
}

#[test]
fn a_plan_has_no_band() {
    let mut editor = markdown("```\nx\n```\n");
    assert_eq!(band(&editor).len(), 3);
    let id = editor.window().buffer();
    assert!(editor.buffer_mut(id).unwrap().set_mode(Mode::Plan));
    editor.org_opened(id);
    assert!(band(&editor).is_empty());
}
