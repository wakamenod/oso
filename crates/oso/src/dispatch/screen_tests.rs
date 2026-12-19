//! Scenario tests of motion by the window's rows, of scrolling another window and of
//! scrolling sideways, with their keys, through the [`Dispatcher`] (ADR 0190, step 5).
//!
//! Must not depend on: `app`, winit, the renderer or the GPU; these run on every
//! OS with no window.

use oso_core::editor::Editor;
use oso_core::selection::MarkActive;
use oso_core::window::{ViewSize, Window, WindowId};

use super::Dispatcher;
use super::motion_tests::{NOTHING, at, cursors, send};
use crate::commands::kept_messages;

/// 100 numbered lines of 3 bytes each.
fn numbered() -> String {
    (0..100).map(|i| format!("{i:02}\n")).collect()
}

fn messages(editor: &Editor) -> Vec<String> {
    kept_messages(editor)
}

fn last_message(editor: &Editor) -> Option<String> {
    messages(editor).last().cloned()
}

/// The tiled windows in `C-x o`'s order.
fn tiled(editor: &Editor) -> Vec<WindowId> {
    editor.frame().windows().iter().map(|(id, _)| *id).collect()
}

fn window(editor: &Editor, id: WindowId) -> &Window {
    editor.window_by_id(id).expect("a window")
}

fn top_of(editor: &Editor, id: WindowId) -> usize {
    let window = window(editor, id);
    let buffer = editor.buffer(window.buffer()).expect("its buffer");
    window.top_row(&buffer.display())
}

fn cursors_of(editor: &Editor, id: WindowId) -> Vec<usize> {
    let selections = window(editor, id).selections.iter();
    selections.map(|s| s.cursor).collect()
}

/// A dispatcher and an editor of [`numbered`] lines split in two, with the ids of the
/// selected window and the other.
fn split() -> (Dispatcher, Editor, WindowId, WindowId) {
    let (mut d, mut editor) = at(&numbered(), &[0]);
    editor.set_view_size(ViewSize::new(21, 20));
    send(&mut d, &mut editor, "C-x 2");
    let windows = tiled(&editor);
    assert_eq!(windows.len(), 2);
    let selected = editor.window().id();
    let other = windows.iter().copied().find(|&id| id != selected);
    (d, editor, selected, other.expect("two windows"))
}

mod window_line {
    use super::*;

    #[test]
    fn m_r_cycles_middle_top_bottom() {
        let (mut d, mut editor) = at(&numbered(), &[4 * 3 + 1]);
        assert!(send(&mut d, &mut editor, "M-r").redraw);
        assert_eq!(cursors(&editor), [5 * 3], "the middle row's start");
        send(&mut d, &mut editor, "M-r");
        assert_eq!(cursors(&editor), [0], "the top");
        send(&mut d, &mut editor, "M-r");
        assert_eq!(cursors(&editor), [9 * 3], "the bottom");
        send(&mut d, &mut editor, "M-r");
        assert_eq!(cursors(&editor), [5 * 3], "round again");
        send(&mut d, &mut editor, "M-r C-f M-r");
        assert_eq!(cursors(&editor), [5 * 3], "another key starts over");
        assert_eq!(editor.top_row(), 0, "nothing scrolls");
    }

    #[test]
    fn a_count_is_a_row_from_the_top_or_the_bottom() {
        let (mut d, mut editor) = at(&numbered(), &[0]);
        send(&mut d, &mut editor, "M-3 M-r");
        assert_eq!(cursors(&editor), [3 * 3]);
        send(&mut d, &mut editor, "C-u 0 M-r");
        assert_eq!(cursors(&editor), [0]);
        send(&mut d, &mut editor, "C-u - M-r");
        assert_eq!(cursors(&editor), [9 * 3], "the last row");
        send(&mut d, &mut editor, "C-u - 3 M-r");
        assert_eq!(cursors(&editor), [7 * 3]);
        send(&mut d, &mut editor, "C-u M-r");
        assert_eq!(cursors(&editor), [4 * 3], "C-u is 4");
        send(&mut d, &mut editor, "M-5 0 M-r");
        assert_eq!(cursors(&editor), [9 * 3], "past the bottom, the bottom");
        send(&mut d, &mut editor, "C-u - 5 0 M-r");
        assert_eq!(cursors(&editor), [0], "past the top, the top");
        assert_eq!(editor.top_row(), 0);
    }

    #[test]
    fn rows_count_from_the_windows_top() {
        let (mut d, mut editor) = at(&numbered(), &[0]);
        send(&mut d, &mut editor, "C-v");
        assert_eq!(editor.top_row(), 8);
        send(&mut d, &mut editor, "M-r");
        assert_eq!(cursors(&editor), [13 * 3]);
        send(&mut d, &mut editor, "M-r");
        assert_eq!(cursors(&editor), [8 * 3]);
        assert_eq!(editor.top_row(), 8);
    }

    #[test]
    fn every_cursor_becomes_one_and_shift_selects() {
        let (mut d, mut editor) = at(&numbered(), &[3, 30, 60]);
        send(&mut d, &mut editor, "M-r");
        assert_eq!(cursors(&editor), [5 * 3]);
        let (mut d, mut editor) = at(&numbered(), &[3]);
        send(&mut d, &mut editor, "M-R");
        let selections = &editor.window().selections;
        assert_eq!(selections.primary().cursor, 5 * 3);
        assert_eq!(selections.primary().mark, Some(3));
        assert!(selections.mark_active().is_active(), "Shift selects");
    }

    #[test]
    fn rows_past_the_text_go_to_its_end() {
        let (mut d, mut editor) = at("a\nb\nc", &[0]);
        send(&mut d, &mut editor, "M-r");
        assert_eq!(cursors(&editor), [5], "the middle row is past the end");
        send(&mut d, &mut editor, "M-r M-r");
        assert_eq!(cursors(&editor), [5]);
        send(&mut d, &mut editor, "M-1 M-r");
        assert_eq!(cursors(&editor), [2]);
    }

    #[test]
    fn a_wrapped_buffer_counts_its_view_rows() {
        let text = format!("{}\nz\n", "x".repeat(100));
        let (mut d, mut editor) = at(&text, &[0]);
        let id = editor.window().buffer();
        assert!(editor.set_wraps(id, true));
        editor.follow_cursor();
        send(&mut d, &mut editor, "M-1 M-r");
        let at = cursors(&editor)[0];
        assert!(at > 0 && at < 100, "a row inside the long line: {at}");
        send(&mut d, &mut editor, "C-u - M-r");
        assert_eq!(
            cursors(&editor),
            [text.len()],
            "the last row is past the text"
        );
    }

    #[test]
    fn isearch_keeps_m_r_for_regexps() {
        let (mut d, mut editor) = at(&numbered(), &[0]);
        send(&mut d, &mut editor, "C-s M-r");
        assert!(editor.isearch().is_some());
        assert_eq!(cursors(&editor), [0], "no motion by rows");
    }
}

mod other_window {
    use super::*;

    #[test]
    fn with_one_window_there_is_none_to_scroll() {
        for keys in [
            "C-M-v",
            "C-M-V",
            "M-<next>",
            "M-<prior>",
            "M-<home>",
            "M-<end>",
            "C-M-L",
        ] {
            let (mut d, mut editor) = at(&numbered(), &[0]);
            assert_eq!(send(&mut d, &mut editor, keys), NOTHING, "{keys}");
            assert_eq!(
                last_message(&editor).as_deref(),
                Some("No other window to scroll"),
                "{keys}"
            );
            assert_eq!((editor.top_row(), cursors(&editor)), (0, vec![0]));
        }
    }

    #[test]
    fn c_m_v_scrolls_the_other_window_by_its_screen_and_moves_its_cursor() {
        let (mut d, mut editor, upper, lower) = split();
        let rows = window(&editor, lower).size().rows;
        assert!(rows > 3, "{rows}");
        let screen = rows - 2;
        assert!(send(&mut d, &mut editor, "C-M-v").redraw);
        assert_eq!(top_of(&editor, lower), screen);
        assert_eq!(cursors_of(&editor, lower), [screen * 3], "into view");
        assert_eq!(editor.window().id(), upper, "still selected");
        assert_eq!((top_of(&editor, upper), cursors(&editor)), (0, vec![0]));
        send(&mut d, &mut editor, "M-3 C-M-v");
        assert_eq!(top_of(&editor, lower), screen + 3);
        send(&mut d, &mut editor, "M-<next>");
        assert_eq!(top_of(&editor, lower), 2 * screen + 3);
        send(&mut d, &mut editor, "C-M-V");
        assert_eq!(top_of(&editor, lower), screen + 3);
        send(&mut d, &mut editor, "M-<prior>");
        assert_eq!(top_of(&editor, lower), 3);
        let bottom = (3 + rows - 1) * 3;
        assert_eq!(
            cursors_of(&editor, lower),
            [bottom],
            "kept in view at the bottom"
        );
        send(&mut d, &mut editor, "C-u - C-M-v");
        assert_eq!(
            top_of(&editor, lower),
            0,
            "a screen back, as far as the top"
        );
        assert_eq!(send(&mut d, &mut editor, "C-M-V"), NOTHING);
        assert_eq!(
            last_message(&editor).as_deref(),
            Some("Beginning of buffer")
        );
        assert_eq!(editor.window().id(), upper);
    }

    #[test]
    fn the_other_windows_cursors_all_stay_in_view() {
        let (mut d, mut editor, upper, lower) = split();
        send(&mut d, &mut editor, "C-x o");
        super::super::motion_tests::place_at(&mut editor, &[0, 3, 6 * 3 * 10]);
        send(&mut d, &mut editor, "C-x o");
        assert_eq!(editor.window().id(), upper);
        send(&mut d, &mut editor, "M-2 C-M-v");
        assert_eq!(top_of(&editor, lower), 2);
        assert_eq!(
            cursors_of(&editor, lower)[..1],
            [2 * 3],
            "the first two met"
        );
        assert_eq!(cursors_of(&editor, lower).len(), 2);
        let rows = window(&editor, lower).size().rows;
        send(&mut d, &mut editor, "M-9 9 C-M-v");
        assert_eq!(last_message(&editor).as_deref(), Some("End of buffer"));
        send(&mut d, &mut editor, "M-9 0 C-M-v");
        assert_eq!(top_of(&editor, lower), 92);
        for at in cursors_of(&editor, lower) {
            let row = at / 3;
            assert!((92..92 + rows).contains(&row), "{at} in view");
        }
    }

    #[test]
    fn the_other_window_is_the_next_in_c_x_o_order() {
        let (mut d, mut editor, _, _) = split();
        send(&mut d, &mut editor, "C-x 2");
        let windows = tiled(&editor);
        assert_eq!(windows.len(), 3);
        for _ in 0..3 {
            let at = windows
                .iter()
                .position(|&id| id == editor.window().id())
                .unwrap();
            let next = windows[(at + 1) % 3];
            let before: Vec<usize> = windows.iter().map(|&id| top_of(&editor, id)).collect();
            send(&mut d, &mut editor, "M-1 C-M-v");
            for (i, &id) in windows.iter().enumerate() {
                let scrolled = usize::from(id == next);
                assert_eq!(top_of(&editor, id), before[i] + scrolled, "window {i}");
            }
            send(&mut d, &mut editor, "C-x o");
        }
    }

    #[test]
    fn m_end_and_m_home_move_the_other_windows_cursor_and_set_its_mark() {
        let (mut d, mut editor, upper, lower) = split();
        assert!(send(&mut d, &mut editor, "M-<end>").redraw);
        let end = numbered().len();
        assert_eq!(cursors_of(&editor, lower), [end]);
        let rows = window(&editor, lower).size().rows;
        assert_eq!(
            top_of(&editor, lower),
            100 - rows / 2,
            "its line in the middle"
        );
        let other = &window(&editor, lower).selections;
        assert_eq!(other.primary().mark, Some(0), "the mark where it was");
        assert_eq!(other.mark_active(), MarkActive::Inactive);
        assert_eq!(last_message(&editor).as_deref(), Some("Mark set"));
        assert_eq!((editor.window().id(), cursors(&editor)), (upper, vec![0]));
        send(&mut d, &mut editor, "M-<home>");
        assert_eq!(
            (top_of(&editor, lower), cursors_of(&editor, lower)),
            (0, vec![0])
        );
        let other = &window(&editor, lower).selections;
        assert_eq!(other.primary().mark, Some(end));
        send(&mut d, &mut editor, "M-5 M-<home>");
        assert_eq!(
            cursors_of(&editor, lower),
            [51 * 3],
            "the line after half way"
        );
        send(&mut d, &mut editor, "M-1 0 M-<end>");
        assert_eq!(cursors_of(&editor, lower), [3], "the line after the start");
    }

    #[test]
    fn c_m_s_l_recenters_the_other_window() {
        let (mut d, mut editor, upper, lower) = split();
        let rows = window(&editor, lower).size().rows;
        // By lines, which scroll as little as shows the cursor: `M-g g` would center it
        // (ADR 0317).
        send(&mut d, &mut editor, "C-x o M-4 9 C-n C-x o");
        assert_eq!(editor.window().id(), upper);
        let followed = top_of(&editor, lower);
        assert_eq!(followed, 50 - rows, "line 50 is row 49");
        assert!(send(&mut d, &mut editor, "C-M-L").redraw);
        assert_eq!(top_of(&editor, lower), 49 - rows / 2, "the middle");
        send(&mut d, &mut editor, "C-M-L");
        assert_eq!(top_of(&editor, lower), 49, "the top");
        send(&mut d, &mut editor, "C-M-L");
        assert_eq!(top_of(&editor, lower), 50 - rows, "the bottom");
        send(&mut d, &mut editor, "C-u 0 C-M-L");
        assert_eq!(top_of(&editor, lower), 49);
        assert_eq!(cursors_of(&editor, lower), [49 * 3], "its cursor stays");
        assert_eq!((top_of(&editor, upper), cursors(&editor)), (0, vec![0]));
    }
}

mod sideways {
    use super::*;

    /// 10 lines of 100 columns.
    fn wide() -> String {
        (0..10).map(|_| format!("{}\n", "x".repeat(100))).collect()
    }

    fn left(editor: &Editor) -> usize {
        editor.window().scroll().left
    }

    #[test]
    fn c_x_less_than_scrolls_the_width_less_two_and_moves_the_cursor_into_view() {
        let (mut d, mut editor) = at(&wide(), &[0, 101]);
        let columns = editor.window().size().columns;
        assert!(send(&mut d, &mut editor, "C-x <").redraw);
        assert_eq!(left(&editor), columns - 2);
        assert_eq!(cursors(&editor), [columns - 2, 101 + columns - 2]);
        send(&mut d, &mut editor, "M-5 C-x >");
        assert_eq!(left(&editor), columns - 7);
        assert_eq!(
            cursors(&editor),
            [columns - 2, 101 + columns - 2],
            "still in view"
        );
        send(&mut d, &mut editor, "C-x >");
        assert_eq!(left(&editor), 0);
        assert_eq!(
            send(&mut d, &mut editor, "C-x >"),
            NOTHING,
            "at the left edge"
        );
        send(&mut d, &mut editor, "C-u - C-x >");
        assert_eq!(left(&editor), 1, "a negative count goes the other way");
    }

    #[test]
    fn scrolling_right_moves_a_cursor_past_the_right_edge_back_into_view() {
        let (mut d, mut editor) = at(&wide(), &[60]);
        let columns = editor.window().size().columns;
        send(&mut d, &mut editor, "C-f C-b");
        let before = left(&editor);
        assert!(before > 10, "{before}");
        send(&mut d, &mut editor, "M-1 0 C-x >");
        assert_eq!(left(&editor), before - 10);
        assert_eq!(
            cursors(&editor),
            [before - 10 + columns - 1],
            "the last column"
        );
    }

    #[test]
    fn wide_characters_stay_whole_in_view() {
        let (mut d, mut editor) = at(&format!("{}\n", "あ".repeat(50)), &[0]);
        send(&mut d, &mut editor, "M-1 9 C-x <");
        assert_eq!(left(&editor), 19);
        assert_eq!(
            cursors(&editor),
            [10 * 3],
            "past the character the edge cuts"
        );
        let columns = editor.window().size().columns;
        send(&mut d, &mut editor, "C-e");
        assert_eq!(left(&editor), 100 + 1 - columns);
        send(&mut d, &mut editor, "M-2 4 C-x >");
        let left = left(&editor);
        assert_eq!(left, 100 + 1 - columns - 24);
        // The last column is the first half of a character, which would not fit.
        let last = left + columns - 1;
        assert_eq!(last % 2, 0);
        assert_eq!(cursors(&editor), [(last / 2 - 1) * 3], "the last that fits");
    }

    #[test]
    fn a_cursor_on_a_short_line_goes_to_its_end() {
        let text = format!("ab\n{}\n", "x".repeat(100));
        let (mut d, mut editor) = at(&text, &[0, 3]);
        send(&mut d, &mut editor, "C-x <");
        assert_eq!(cursors(&editor)[0], 2, "the short line's end");
        assert_eq!(left(&editor), 2, "the view comes back to the primary");
    }

    #[test]
    fn nothing_scrolls_sideways_while_the_buffer_wraps() {
        let (mut d, mut editor) = at(&wide(), &[0]);
        let id = editor.window().buffer();
        assert!(editor.set_wraps(id, true));
        editor.follow_cursor();
        assert_eq!(send(&mut d, &mut editor, "C-x <"), NOTHING);
        assert_eq!((left(&editor), cursors(&editor)), (0, vec![0]));
        assert_eq!(send(&mut d, &mut editor, "C-x >"), NOTHING);
    }
}

/// A jump to a line (ADR 0317): one out of view lands in the middle row, one in view stays.
mod jumps {
    use super::*;

    #[test]
    fn goto_line_centers_a_line_out_of_view_and_leaves_one_in_view() {
        let (mut d, mut editor) = at(&numbered(), &[0]);
        editor.set_view_size(ViewSize::new(10, 20));
        let id = editor.window().id();
        send(&mut d, &mut editor, "M-g g 8 RET");
        assert_eq!((top_of(&editor, id), cursors(&editor)), (0, vec![7 * 3]));
        send(&mut d, &mut editor, "M-g g 6 1 RET");
        assert_eq!(top_of(&editor, id), 55, "line 61 is row 60, in the middle");
        send(&mut d, &mut editor, "M-g g 5 8 RET");
        assert_eq!(top_of(&editor, id), 55, "in view");
        send(&mut d, &mut editor, "M-g M-g 2 1 RET");
        assert_eq!(cursors(&editor), [20 * 3]);
        assert_eq!(top_of(&editor, id), 15, "consult-goto-line too");
    }
}
