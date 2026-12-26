//! Tests that the windows on a buffer draw, wrap, scroll and take clicks over its inlay hints
//! (ADR 0369), and that what reads the text sees none.
//!
//! Must not depend on: `command` or `keymap`.

use proptest::prelude::*;

use crate::buffer::{Buffer, BufferId, Replacement};
use crate::display_map::{DisplayPoint, Hint};
use crate::editor::Editor;
use crate::editor::edit_tests::{editor_with, set_at};
use crate::editor::wrap_tests::{fresh, rows, settle};
use crate::frame::{CellRect, FrameSize, PixelGrid, match_cells};
use crate::window::ViewSize;

fn hint(offset: usize, text: &str) -> Hint {
    Hint {
        offset,
        text: text.to_owned(),
    }
}

/// What the selected window's row `index` shows, blank before its text left out.
fn shown(editor: &Editor, index: usize) -> String {
    let screen = editor.screen_now();
    let row = &screen.rows()[index];
    let columns = screen.drawn(row);
    let display = editor.current().1.drawn();
    display
        .clusters(DisplayPoint::new(row.line, columns.start))
        .take_while(|cluster| cluster.column < columns.end.min(row.end_column))
        .map(|cluster| cluster.text)
        .collect()
}

fn hinted(text: &str, hints: &[Hint], size: ViewSize) -> (Editor, BufferId) {
    let (mut editor, id) = editor_with(text);
    editor.set_view_size(size);
    assert!(editor.set_hints(id, 0..usize::MAX, hints));
    (editor, id)
}

#[test]
fn a_window_draws_the_hints_and_the_text_has_none() {
    let hints = [hint(5, ": i32"), hint(16, ": i32")];
    let (mut editor, id) = hinted("let n = 1;\nlet m = n;\n", &hints, ViewSize::new(5, 40));
    assert_eq!(shown(&editor, 0), "let n: i32 = 1;");
    assert_eq!(shown(&editor, 1), "let m: i32 = n;");
    let buffer = editor.buffer(id).unwrap();
    assert_eq!(buffer.display().row_cells(0), 10);
    assert_eq!(buffer.revision(), 0);
    assert!(!editor.set_hints(id, 0..usize::MAX, &hints), "the same");
    assert!(editor.set_hints(id, 0..1, &[]));
    assert_eq!(shown(&editor, 0), "let n = 1;");
    assert_eq!(shown(&editor, 1), "let m: i32 = n;");
}

#[test]
fn a_wrapped_window_wraps_the_hints_too() {
    let text = "call(one, two, three)\n";
    let (mut editor, id) = editor_with(text);
    editor.set_view_size(ViewSize::new(6, 16));
    editor.set_wraps(id, true);
    settle(&mut editor);
    assert_eq!(rows(&editor), [(0, true), (15, false), (22, false)]);
    let hints = [hint(5, "a: "), hint(10, "b: "), hint(15, "c: ")];
    assert!(editor.set_hints(id, 0..1, &hints));
    settle(&mut editor);
    assert_eq!(rows(&editor), fresh(&editor));
    assert_eq!(shown(&editor, 0), "call(a: one, ");
    assert_eq!(shown(&editor, 1), "b: two, ");
    assert_eq!(shown(&editor, 2), "c: three)");
}

#[test]
fn a_window_narrower_than_a_hint_scrolls_past_it_and_back() {
    let text = "a b\n".repeat(3) + "end\n";
    let hints = [hint(2, &"x".repeat(35)), hint(6, &"y".repeat(35))];
    let (mut editor, id) = hinted(&text, &hints, ViewSize::new(3, 10));
    editor.set_wraps(id, true);
    settle(&mut editor);
    let top = |editor: &Editor| editor.window().scroll().start;
    let mut tops = vec![top(&editor)];
    for lines in [1, -1] {
        for _ in 0..rows(&editor).len() {
            let _ = editor.scroll_lines(lines);
            tops.push(top(&editor));
        }
    }
    assert_eq!(tops.first(), tops.last(), "back at the start: {tops:?}");
    assert!(tops.iter().max() >= Some(&8), "past the hints: {tops:?}");
}

#[test]
fn a_click_on_a_hint_goes_to_its_place_and_one_after_it_to_the_text_there() {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", "let n = 1;\n"));
    editor.set_frame_size(FrameSize {
        rows: 12,
        columns: 40,
    });
    editor.set_pixel_grid(PixelGrid::new(10.0, 20.0));
    let id = editor.window().buffer();
    editor.set_hints(id, 0..1, &[hint(5, ": i32")]);
    let window = editor.window().id();
    let mut click = |column: u32| {
        editor.click_point(window, 7, editor.cell_widths()[0] * column);
        editor.window().selections.primary().cursor
    };
    assert_eq!([4, 5, 9, 10, 11].map(&mut click), [4, 5, 5, 5, 6]);
    assert_eq!(click(39), 10);
}

#[test]
fn a_match_or_a_region_that_ends_at_a_hint_leaves_it_out_and_one_over_it_takes_it_in() {
    let (editor, _) = hinted("ab cd\n", &[hint(2, "123")], ViewSize::new(5, 40));
    let area = CellRect {
        row: 0,
        column: 0,
        rows: 5,
        columns: 40,
    };
    let display = editor.current().1.drawn();
    let cells = |range| {
        let mut out = Vec::new();
        match_cells(area, &editor.screen_now(), &display, &[range], &mut out);
        assert_eq!(out.len(), 1);
        (out[0].column, out[0].columns)
    };
    assert_eq!(cells(0..2), (0, 2));
    assert_eq!(cells(2..5), (5, 3));
    assert_eq!(cells(1..3), (1, 5));
}

#[test]
fn moving_and_copying_go_by_the_text() {
    let (mut editor, _) = hinted("ab cd\n", &[hint(2, "123")], ViewSize::new(5, 40));
    let display = editor.current().1.display();
    let window = editor.current_mut().0;
    window.selections = set_at(&[3]);
    let primary = |editor: &Editor| editor.window().selections.primary().cursor;
    for expected in [2, 1] {
        let cursor = primary(&editor);
        let back = crate::motion::prev_cluster(&display, cursor).unwrap();
        editor.current_mut().0.selections = set_at(&[back]);
        assert_eq!(primary(&editor), expected);
    }
}

type Op = (usize, usize, usize, Vec<(usize, usize)>);

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// Whatever sets hints, edits, undoes, folds, scrolls or wraps, the windows' rows are those of
    /// a wrap from scratch, and the primary cursor, once followed, is in view.
    #[test]
    fn windows_follow_hints_edits_folds_and_scrolls(
        text in "[ab \t\n日(]{0,80}",
        ops in prop::collection::vec(
            (
                0..9usize,
                any::<usize>(),
                0..4usize,
                prop::collection::vec((any::<usize>(), 0..4usize), 0..5),
            ),
            1..12,
        ),
        columns in 10usize..24,
    ) {
        let (mut editor, id) = editor_with(&text);
        editor.set_view_size(ViewSize::new(4, columns));
        editor.set_wraps(id, true);
        for (op, at, pick, places) in ops as Vec<Op> {
            let now = editor.buffer(id).unwrap().text().to_string();
            let bound = |at: usize| now.floor_char_boundary(at % (now.len() + 1));
            let start = bound(at);
            let end = now.floor_char_boundary((start + pick).min(now.len()));
            editor.begin_undo_group();
            match op {
                0 | 1 => {
                    let edit = Replacement {
                        range: start..end,
                        text: ["", "a", "\n", "b 日"][pick],
                    };
                    let _ = editor.apply_edits(id, &[edit]);
                }
                2 => {
                    let _ = editor.undo();
                }
                3 => {
                    editor.fold(id, start..end, " ▼");
                }
                4 => {
                    editor.unfold(id, start..end);
                }
                5 => {
                    let _ = editor.scroll_lines(isize::try_from(pick).unwrap() - 1);
                }
                6 => {
                    let wraps = editor.buffer(id).unwrap().wraps();
                    editor.set_wraps(id, !wraps);
                }
                _ => {
                    let hints: Vec<Hint> = places
                        .iter()
                        .map(|(at, pick)| {
                            hint(bound(*at), [": T", "ab: ", "日", "a long hint "][*pick])
                        })
                        .collect();
                    let line = at % editor.buffer(id).unwrap().text().line_count();
                    editor.set_hints(id, line..line + 1 + pick, &hints);
                }
            }
            editor.follow_cursor();
            if editor.buffer(id).unwrap().wraps() {
                settle(&mut editor);
                prop_assert_eq!(rows(&editor), fresh(&editor));
            }
            let (window, buffer) = editor.current();
            let point = window.cursor_point(&buffer.drawn());
            prop_assert!(editor.screen_now().row_of(point).is_some());
        }
    }
}
