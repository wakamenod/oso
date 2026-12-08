//! Tests of the folding of a PDF's outline (ADR 0231, step 5d-2): the folds each command
//! leaves, behind `...`, where it leaves point and the mark, what it says at an edge, the
//! top level alone for a long outline, the path `.` shows, and that nothing runs elsewhere.
//!
//! Must not depend on: the host or the view helper; the outline's text is made here.

use oso_core::buffer::{BufferId, Mode};
use oso_core::command::{Args, Prefix};
use oso_core::editor::Editor;
use oso_core::selection::SelectionSet;

use super::shown::{AT_TOP, NO_LEVEL, NO_NEXT};
use crate::commands::tests::{editor, run};

/// `A`, `A1`, `A1x`, `A2`, `B`, `B1`, `C`, `C1`, laid out as the host lays out an outline.
const TEXT: &str = "A (1)\n  A1 (2)\n    A1x (3)\n  A2 (4)\nB (5)\n  B1 (6)\nC (7)\n  C1 (8)";

/// An editor whose selected window shows an outline buffer of `text`.
fn outline(text: &str) -> (Editor, BufferId) {
    let mut editor = editor("text");
    let id = editor.add_internal_buffer("*Outline a.pdf*", Mode::PdfOutline);
    editor.set_internal_text(id, text);
    editor.show(id);
    (editor, id)
}

/// The lines that show, as `1` for a shown line and `0` for a hidden one.
fn rows(editor: &Editor) -> String {
    let buffer = editor.current().1;
    let (text, display) = (buffer.text(), buffer.display());
    (0..text.line_count())
        .map(|row| {
            if display.is_folded(text.line_start(row)) {
                '0'
            } else {
                '1'
            }
        })
        .collect()
}

/// Puts point at the start of `line`.
fn at(editor: &mut Editor, line: usize) {
    let start = editor.current().1.text().line_start(line);
    editor.current_mut().0.selections = SelectionSet::new(start);
}

/// Point's line and column.
fn point(editor: &Editor) -> (usize, usize) {
    let (window, buffer) = editor.current();
    let point = buffer
        .text()
        .offset_to_point(window.selections.primary().cursor);
    (point.row, point.column)
}

fn ok(editor: &mut Editor, name: &str, args: Args) {
    let (result, _) = run(editor, name, args);
    assert_eq!(result, Ok(()), "{name}");
}

fn number(n: isize) -> Args {
    Args::with_prefix(Some(Prefix::Number(n)))
}

#[test]
fn tab_folds_the_entry_s_lines_behind_an_ellipsis_after_it_and_shows_its_children() {
    let (mut editor, id) = outline(TEXT);
    ok(&mut editor, "outline-toggle-children", Args::NONE);
    assert_eq!(rows(&editor), "10001111");
    let buffer = editor.buffer(id).unwrap();
    let text = buffer.text();
    let folds: Vec<_> = buffer
        .display()
        .folds_in(0..text.len())
        .map(|fold| (fold.range, fold.placeholder.to_owned()))
        .collect();
    assert_eq!(
        folds,
        [(text.line_end(0)..text.line_end(3), "...".to_owned())]
    );
    ok(&mut editor, "outline-toggle-children", Args::NONE);
    assert_eq!(rows(&editor), "11011111");
    assert_eq!(point(&editor), (0, 0), "point stays");
}

#[test]
fn d_s_a_and_q_hide_and_show_as_outline_mode_does() {
    let (mut editor, _) = outline(TEXT);
    ok(&mut editor, "outline-hide-sublevels", Args::NONE);
    assert_eq!(
        rows(&editor),
        "10001010",
        "on a top-level entry, the top level"
    );
    ok(&mut editor, "outline-show-all", Args::NONE);
    assert_eq!(rows(&editor), "11111111");
    at(&mut editor, 1);
    ok(&mut editor, "outline-hide-sublevels", Args::NONE);
    assert_eq!(rows(&editor), "11011111", "down to A1's level");
    ok(&mut editor, "outline-hide-sublevels", number(1));
    assert_eq!(rows(&editor), "10001010");
    let (result, _) = run(&mut editor, "outline-hide-sublevels", number(0));
    assert_eq!(result, Err(NO_LEVEL.to_owned()));
    ok(&mut editor, "outline-show-all", Args::NONE);
    at(&mut editor, 4);
    ok(&mut editor, "outline-hide-subtree", Args::NONE);
    assert_eq!(rows(&editor), "11111011");
    ok(&mut editor, "outline-show-subtree", Args::NONE);
    assert_eq!(rows(&editor), "11111111");
}

#[test]
fn u_f_and_b_go_to_the_line_s_start_and_u_sets_the_mark() {
    let (mut editor, _) = outline(TEXT);
    let from = editor.current().1.text().line_start(2) + 4;
    editor.current_mut().0.selections = SelectionSet::new(from);
    ok(&mut editor, "pdf-outline-up-heading", Args::NONE);
    assert_eq!(point(&editor), (1, 0));
    assert_eq!(editor.current().0.selections.primary().mark, Some(from));
    ok(&mut editor, "pdf-outline-up-heading", number(5));
    assert_eq!(point(&editor), (0, 0));
    let (result, _) = run(&mut editor, "pdf-outline-up-heading", Args::NONE);
    assert_eq!(result, Err(AT_TOP.to_owned()));
    ok(&mut editor, "outline-forward-same-level", number(2));
    assert_eq!(point(&editor), (6, 0));
    let (result, _) = run(&mut editor, "outline-forward-same-level", Args::NONE);
    assert_eq!(result, Err(NO_NEXT.to_owned()));
    assert_eq!(point(&editor), (6, 0));
    ok(&mut editor, "outline-backward-same-level", Args::NONE);
    assert_eq!(point(&editor), (4, 0));
}

#[test]
fn the_end_is_the_last_entry_that_shows_and_the_mark_is_set() {
    let (mut editor, _) = outline(TEXT);
    ok(&mut editor, "outline-hide-sublevels", number(1));
    ok(&mut editor, "pdf-outline-end-of-buffer", Args::NONE);
    assert_eq!(point(&editor), (6, 0), "C, as C1 is hidden");
    assert_eq!(rows(&editor), "10001010", "nothing opens");
    assert_eq!(editor.current().0.selections.primary().mark, Some(0));
    ok(&mut editor, "outline-show-all", Args::NONE);
    ok(&mut editor, "pdf-outline-end-of-buffer", Args::NONE);
    assert_eq!(point(&editor), (7, 0));
}

#[test]
#[cfg(any(unix, windows))]
fn a_long_outline_shows_its_top_level_and_a_short_one_all_of_it() {
    let rows_of_frame = editor("text").frame().size().rows;
    let long: Vec<String> = (0..rows_of_frame * 2)
        .map(|n| {
            if n % 2 == 0 {
                format!("Part ({n})")
            } else {
                format!("  Section ({n})")
            }
        })
        .collect();
    let (mut editor, id) = outline(&long.join("\n"));
    super::fold_long(&mut editor, id);
    assert!(
        rows(&editor)
            .chars()
            .skip(1)
            .step_by(2)
            .all(|row| row == '0')
    );
    assert!(rows(&editor).chars().step_by(2).all(|row| row == '1'));
    let (mut editor, id) = outline(TEXT);
    ok(&mut editor, "outline-hide-sublevels", number(1));
    super::fold_long(&mut editor, id);
    assert_eq!(rows(&editor), "11111111", "a short one's folds go");
}

#[test]
#[cfg(any(unix, windows))]
fn the_entry_dot_goes_to_shows_with_the_children_of_each_entry_above_it() {
    let (mut editor, id) = outline(TEXT);
    ok(&mut editor, "outline-hide-sublevels", number(1));
    super::open_to(&mut editor, id, 2);
    assert_eq!(rows(&editor), "11111010");
}

#[test]
fn the_commands_run_in_a_pdf_s_outline_only() {
    let mut editor = editor("A (1)\n  A1 (2)");
    for name in [
        "outline-toggle-children",
        "outline-hide-sublevels",
        "pdf-outline-up-heading",
        "outline-forward-same-level",
        "pdf-outline-end-of-buffer",
    ] {
        let (result, _) = run(&mut editor, name, Args::NONE);
        assert_eq!(result, Err("Not in a PDF's outline".to_owned()), "{name}");
    }
}
