//! Tests of point by number and the goal column: characters of several bytes, a column inside
//! a tab or a wide character, several cursors, Shift, and a goal column kept by `C-n` and
//! cleared by `C-u C-x C-n` (ADR 0190, step 6).
//!
//! Must not depend on: winit, the GPU or `bindings`.

use oso_core::command::{Args, Ctx, Invocation, Prefix};
use oso_core::editor::Editor;
use oso_core::selection::{Selection, SelectionSet};

use crate::commands::messages::kept_messages;
use crate::commands::registry;
use crate::commands::tests::{cursor, editor, run};

/// Runs `name` with `answer` as what its prompt read, with Shift if `shifted`.
fn answer(editor: &mut Editor, name: &str, answer: &str, shifted: bool) -> Result<(), String> {
    let registry = registry();
    let id = registry.lookup(name).unwrap();
    let invocation = Invocation {
        answer: Some(answer),
        shifted,
        ..Invocation::default()
    };
    let mut ctx = Ctx::invoked(editor, invocation);
    let result = registry.execute(id, &mut ctx, Args::NONE);
    result.map_err(|error| error.to_string())
}

fn cursors(editor: &Editor) -> Vec<usize> {
    let selections = editor.window().selections.iter();
    selections.map(|s| s.cursor).collect()
}

fn set_cursors(editor: &mut Editor, offsets: &[usize]) {
    let selections = offsets.iter().map(|&at| Selection::at(at)).collect();
    editor.current_mut().0.selections = SelectionSet::from_parts(selections, 0).unwrap();
}

fn last_message(editor: &Editor) -> String {
    kept_messages(editor).pop().unwrap_or_default()
}

#[test]
fn goto_char_counts_characters_of_several_bytes_from_one() {
    // a あ 😀 e ◌́ x \r \n b: 9 characters, 15 bytes.
    let mut editor = editor("a\u{3042}\u{1F600}e\u{301}x\r\nb");
    for (n, offset) in [
        ("3", 4),
        ("1", 0),
        ("2", 1),
        ("4", 8),
        ("6", 11),
        ("9", 14),
        ("10", 15),
    ] {
        assert_eq!(answer(&mut editor, "goto-char", n, false), Ok(()));
        assert_eq!(cursor(&editor), offset, "character {n}");
    }
}

#[test]
fn goto_char_stops_at_a_cluster_s_start_and_clamps_to_the_buffer() {
    let mut editor = editor("a\u{3042}\u{1F600}e\u{301}x\r\nb");
    for (n, offset, why) in [
        ("5", 8, "a combining mark goes with its letter"),
        ("8", 12, "the \\n of a \\r\\n"),
        ("100", 15, "past the last character"),
        ("0", 0, "before the first"),
        ("-3", 0, "a negative number"),
    ] {
        assert_eq!(answer(&mut editor, "goto-char", n, false), Ok(()));
        assert_eq!(cursor(&editor), offset, "{why}");
    }
}

#[test]
fn goto_char_leaves_one_cursor_sets_no_mark_and_selects_with_shift() {
    let mut editor = editor("abc\ndef\nghi");
    set_cursors(&mut editor, &[0, 4, 8]);
    assert_eq!(answer(&mut editor, "goto-char", "6", false), Ok(()));
    assert_eq!(cursors(&editor), [5]);
    let primary = *editor.window().selections.primary();
    assert_eq!(primary.mark, None, "no mark, unlike goto-line");
    assert_eq!(answer(&mut editor, "goto-char", "2", true), Ok(()));
    let primary = *editor.window().selections.primary();
    assert_eq!((primary.cursor, primary.mark), (1, Some(5)));
}

#[test]
fn goto_char_with_no_number_fails() {
    let mut editor = editor("abc");
    let (result, _) = run(&mut editor, "goto-char", Args::NONE);
    assert_eq!(result, Err("goto-char needs a character number".into()));
}

#[test]
fn move_to_column_goes_past_a_tab_or_a_wide_character_it_lands_in() {
    // Tabs are 8 cells. Line 1: a, a tab over cells 1 to 7, b at 8. Line 2: a, 日 over cells
    // 1 and 2, b at 3. Line 3: xy.
    let text = "a\tb\na\u{65E5}b\nxy";
    let mut editor = editor(text);
    set_cursors(&mut editor, &[0, 4, 10]);
    assert_eq!(answer(&mut editor, "move-to-column", "3", false), Ok(()));
    assert_eq!(
        cursors(&editor),
        [2, 8, 12],
        "past the tab, at b, the line's end"
    );
    assert_eq!(answer(&mut editor, "move-to-column", "2", false), Ok(()));
    assert_eq!(
        cursors(&editor),
        [2, 8, 12],
        "inside the tab, inside 日, the end"
    );
    assert_eq!(answer(&mut editor, "move-to-column", "1", false), Ok(()));
    assert_eq!(cursors(&editor), [1, 5, 11], "where the tab and 日 start");
    assert_eq!(answer(&mut editor, "move-to-column", "0", false), Ok(()));
    assert_eq!(cursors(&editor), [0, 4, 10]);
    assert_eq!(answer(&mut editor, "move-to-column", "9", false), Ok(()));
    assert_eq!(answer(&mut editor, "move-to-column", "-2", false), Ok(()));
    assert_eq!(
        cursors(&editor),
        [0, 4, 10],
        "a negative column is the first"
    );
}

#[test]
fn move_to_column_selects_with_shift_and_needs_a_number() {
    let mut editor = editor("abcdef");
    assert_eq!(answer(&mut editor, "move-to-column", "4", true), Ok(()));
    let primary = *editor.window().selections.primary();
    assert_eq!((primary.cursor, primary.mark), (4, Some(0)));
    let (result, _) = run(&mut editor, "move-to-column", Args::NONE);
    assert_eq!(result, Err("move-to-column needs a column number".into()));
}

#[test]
fn a_goal_column_is_kept_by_c_n_and_cleared_by_c_u_c_x_c_n() {
    let mut editor = editor("abcdef\nab\nabcdef");
    let _ = run(&mut editor, "forward-char", Args::numeric(4));
    assert_eq!(run(&mut editor, "set-goal-column", Args::NONE).0, Ok(()));
    assert_eq!(
        last_message(&editor),
        "Goal column 4 (use C-u C-x C-n to unset it)"
    );
    assert_eq!(editor.current().1.goal_column(), Some(4));

    // From a line's end, the goal column wins over staying at line ends.
    let _ = run(&mut editor, "move-end-of-line", Args::NONE);
    let _ = run(&mut editor, "next-line", Args::NONE);
    assert_eq!(cursor(&editor), 9, "the end of the short line");
    let _ = run(&mut editor, "next-line", Args::NONE);
    assert_eq!(cursor(&editor), 14, "column 4 again");
    let _ = run(&mut editor, "forward-char", Args::NONE);
    let _ = run(&mut editor, "previous-line", Args::numeric(2));
    assert_eq!(cursor(&editor), 4, "a motion between keeps it too");

    let universal = Args::with_prefix(Some(Prefix::Universal(4)));
    assert_eq!(run(&mut editor, "set-goal-column", universal).0, Ok(()));
    assert_eq!(last_message(&editor), "No goal column");
    assert_eq!(editor.current().1.goal_column(), None);
    let _ = run(&mut editor, "move-end-of-line", Args::NONE);
    let _ = run(&mut editor, "next-line", Args::numeric(2));
    assert_eq!(cursor(&editor), 16, "line ends again, with no goal column");
}

#[test]
fn a_goal_column_counts_cells_and_moves_every_cursor() {
    let mut editor = editor("\u{65E5}\u{672C}\u{8A9E}\nabcdef\nabcdef");
    let _ = run(&mut editor, "forward-char", Args::NONE);
    let _ = run(&mut editor, "set-goal-column", Args::NONE);
    assert_eq!(
        last_message(&editor),
        "Goal column 2 (use C-u C-x C-n to unset it)"
    );
    set_cursors(&mut editor, &[10, 17]);
    let _ = run(&mut editor, "previous-line", Args::NONE);
    assert_eq!(cursors(&editor), [3, 12], "column 2 of the lines above");
}
