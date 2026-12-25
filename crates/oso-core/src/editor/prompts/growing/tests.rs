//! The tests of an answer that grows: its rows and its window's, the cursor in view, where the
//! float stays, double-width text, what is being composed, and the prompts that keep one row.
//!
//! Must not depend on: `command` or `keymap`, or the host's window.

use crate::buffer::{Buffer, Replacement};
use crate::display_map::Preedit;
use crate::editor::Editor;
use crate::frame::{CellRect, FloatFamily, FrameSize, list_top};
use crate::minibuffer::Kind;
use crate::selection::SelectionSet;

const TEXT: Kind = Kind::Text { history: None };

/// The columns of text one row holds: 68, less 2 of padding a side and the cursor's.
const HOLDS: usize = 63;

fn editor(rows: usize, columns: usize) -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_text("main.rs", "fn main() {}\n"));
    editor.set_frame_size(FrameSize { rows, columns });
    editor
}

fn asked(kind: Kind) -> Editor {
    let mut editor = editor(42, 220);
    editor.open_prompt("Your answer: ", kind).unwrap();
    editor
}

/// Puts `text` in the place of the whole answer, the cursor after it.
fn answer(editor: &mut Editor, text: &str) {
    let (id, len) = {
        let (window, buffer) = editor.current();
        (window.buffer(), buffer.text().len())
    };
    let whole = Replacement {
        range: 0..len,
        text,
    };
    editor.apply_edits(id, &[whole]).unwrap();
    editor.current_mut().0.selections = SelectionSet::new(text.len());
    settle(editor);
}

/// Follows the cursor until the rows are wrapped: a command's budget in tests wraps a few bytes.
fn settle(editor: &mut Editor) {
    for _ in 0..40 {
        editor.refill_wraps();
        editor.follow_cursor();
    }
}

/// The answer's rows, which its window's are too, and its field's in a float.
fn rows(editor: &Editor) -> usize {
    let layout = editor.prompt_layout().unwrap();
    assert!(editor.prompt_on_echo_row() || layout.field.rows == layout.input.rows);
    assert_eq!(editor.current().0.size().rows, layout.input.rows);
    layout.input.rows
}

fn outer(editor: &Editor) -> CellRect {
    editor.prompt_layout().unwrap().regions.outer
}

/// The cursor's row in the window, which must show it.
fn cursor_row(editor: &Editor) -> usize {
    let (window, buffer) = editor.current();
    let row = window
        .cursor_px((&buffer.display(), editor.row_heights()), None)
        .expect("the cursor shows")
        .row;
    assert!(row < window.size().rows);
    row
}

#[test]
fn a_text_grows_from_one_row_to_three_scrolls_past_them_and_shrinks_again() {
    let mut editor = asked(TEXT);
    let empty = outer(&editor);
    assert_eq!((rows(&editor), empty.columns), (1, 68));
    for (typed, wanted) in [
        (1, 1),
        (HOLDS, 1),
        (HOLDS + 1, 2),
        (2 * HOLDS, 2),
        (2 * HOLDS + 1, 3),
        (3 * HOLDS, 3),
    ] {
        answer(&mut editor, &"x".repeat(typed));
        assert_eq!(rows(&editor), wanted, "{typed} columns");
        assert_eq!(cursor_row(&editor), wanted - 1);
        let now = outer(&editor);
        assert_eq!(now.rows, empty.rows + wanted - 1);
        assert_eq!(
            (now.row, now.column, now.columns),
            (empty.row, empty.column, empty.columns),
            "it grows down, and nothing else moves"
        );
    }
    answer(&mut editor, &"x".repeat(10 * HOLDS));
    assert_eq!(rows(&editor), 3);
    assert_eq!(cursor_row(&editor), 2, "the last row shows");
    assert!(editor.current().0.scroll().start > 0, "scrolled");
    answer(&mut editor, "short");
    assert_eq!((rows(&editor), cursor_row(&editor)), (1, 0));
    assert_eq!(outer(&editor), empty);
}

/// Deleting from the end of a long answer, a character at a time: no blank row shows under it
/// while rows above are out of view.
#[test]
fn deleting_brings_back_the_rows_above_until_one_is_left() {
    let mut editor = asked(TEXT);
    let mut left = 5 * HOLDS;
    answer(&mut editor, &"x".repeat(left));
    let id = editor.current().0.buffer();
    while left > 0 {
        left -= 1;
        let last = Replacement {
            range: left..left + 1,
            text: "",
        };
        editor.apply_edits(id, &[last]).unwrap();
        settle(&mut editor);
        let whole = left.div_ceil(HOLDS).max(1);
        let (shown, cursor) = (rows(&editor), cursor_row(&editor));
        assert_eq!(shown, whole.min(3), "{left} left");
        assert_eq!(cursor, shown - 1, "{left} left");
    }
}

#[test]
fn double_width_text_grows_by_its_columns() {
    let mut editor = asked(TEXT);
    let holds = HOLDS / 2;
    for (typed, wanted) in [(20, 1), (holds, 1), (holds + 1, 2), (2 * holds + 1, 3)] {
        answer(&mut editor, &"潮".repeat(typed));
        assert_eq!(rows(&editor), wanted, "{typed} characters");
        assert_eq!(cursor_row(&editor), wanted - 1);
    }
    answer(&mut editor, &"潮".repeat(200));
    assert_eq!((rows(&editor), cursor_row(&editor)), (3, 2));
}

#[test]
fn what_is_being_composed_has_its_row_before_it_is_committed() {
    let mut editor = asked(TEXT);
    answer(&mut editor, &"潮".repeat(HOLDS / 2));
    assert_eq!(rows(&editor), 1);
    editor.set_preedit(Some(Preedit::new("しお".into(), None)));
    assert_eq!(rows(&editor), 2);
    editor.set_preedit(None);
    assert_eq!(rows(&editor), 1, "let go");
}

#[test]
fn it_opens_on_completions_top_row_and_goes_up_only_as_far_as_it_must() {
    let mut roomy = asked(TEXT);
    let top = list_top(roomy.float_anchor(FloatFamily::Ask));
    assert_eq!(outer(&roomy).row, top);
    answer(&mut roomy, &"x".repeat(3 * HOLDS));
    assert_eq!(outer(&roomy).row, top);
    for frame_rows in 3..24 {
        let mut low = editor(frame_rows, 220);
        low.open_prompt("Your answer: ", TEXT).unwrap();
        answer(&mut low, &"x".repeat(3 * HOLDS));
        let (float, anchor) = (outer(&low), low.float_anchor(FloatFamily::Ask));
        assert!(
            float.row + float.rows <= anchor.row + anchor.rows,
            "{frame_rows}"
        );
        assert!(float.row <= list_top(anchor), "{frame_rows}");
    }
}

#[test]
fn a_narrow_window_keeps_two_columns_at_each_side() {
    for columns in 48..90 {
        let mut editor = editor(42, columns);
        editor.open_prompt("Your answer: ", TEXT).unwrap();
        let (float, anchor) = (outer(&editor), editor.float_anchor(FloatFamily::Ask));
        assert_eq!(float.columns, 68.min(anchor.columns - 4), "{columns}");
        assert!(float.column >= anchor.column + 2, "{columns}");
        assert!(float.column + float.columns + 2 <= anchor.column + anchor.columns);
        answer(&mut editor, &"x".repeat(200));
        assert_eq!((rows(&editor), cursor_row(&editor)), (3, 2), "{columns}");
    }
}

#[test]
fn a_number_and_a_passphrase_keep_one_row() {
    for kind in [Kind::Number { history: None }, Kind::Passphrase] {
        let mut editor = asked(kind);
        answer(&mut editor, &"1".repeat(3 * HOLDS));
        assert_eq!(rows(&editor), 1);
        assert_eq!(outer(&editor).columns, 68);
        assert!(!editor.current().1.wraps());
    }
}

#[test]
fn over_a_page_an_answer_keeps_one_row_and_scrolls_sideways() {
    let mut editor = editor(42, 120);
    let page = editor.add_page_buffer("*web: example.com*");
    editor.show(page);
    editor.open_prompt("Your answer: ", TEXT).unwrap();
    assert!(editor.prompt_on_echo_row());
    answer(&mut editor, &"x".repeat(500));
    assert_eq!((rows(&editor), cursor_row(&editor)), (1, 0));
    assert!(!editor.current().1.wraps());
    assert!(editor.current().0.scroll().left > 0, "sideways");
}

#[test]
fn a_prompt_under_another_grows_again_once_that_closes() {
    let mut editor = asked(TEXT);
    answer(&mut editor, &"x".repeat(HOLDS + 1));
    editor.open_prompt("Again: ", TEXT).unwrap();
    assert_eq!(rows(&editor), 1);
    editor.quit();
    assert_eq!((rows(&editor), cursor_row(&editor)), (2, 1));
}
