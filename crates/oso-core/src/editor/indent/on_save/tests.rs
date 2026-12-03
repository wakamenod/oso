//! The tests of `[save] indent` (ADR 0216): a save reindents the lines edited since the file
//! was read or saved, or every line, by the mode's rules, before the whitespace cleanup and in
//! one undo step with it, and never refuses.
//!
//! Must not depend on: threads or the file system; a test runs the cleanup's scan itself.

use std::path::PathBuf;

use super::{all_rows, edited_runs, holds_cursor, within_budget};
use crate::buffer::{Buffer, Mode, ReadOnly};
use crate::display_map::TabWidth;
use crate::editor::TRIM_ON_THE_UI_THREAD;
use crate::editor::trim_tests::{edit, put_cursor, save, stamp, text, visiting};
use crate::editor::{Editor, IndentOnSave, SaveRefused, TrimOnSave};
use crate::indent::{Settings, Style};
use crate::load::decode_all;
use crate::rope::Rope;

/// An editor visiting `content` in a file named `name`, with `[save] indent` as `on_save` and
/// no whitespace cleanup.
fn visiting_with(name: &str, content: &str, on_save: IndentOnSave) -> Editor {
    let mut editor = visiting(name, content);
    editor.set_trim_whitespace(TrimOnSave::Off);
    editor.set_indent_on_save(on_save);
    editor
}

/// A function whose body is past the cleanup's budget on the UI thread, within the reindent's,
/// its lines not indented and each with a trailing space.
fn large_function() -> String {
    format!(
        "fn f() {{\n{}}}\n",
        "x; \n".repeat(TRIM_ON_THE_UI_THREAD / 4 + 1)
    )
}

/// The ranges `pairs` give, each its start and its end: one range alone, as an array, is
/// something clippy takes for a mistake.
fn ranges(pairs: &[(usize, usize)]) -> Vec<std::ops::Range<usize>> {
    pairs.iter().map(|&(first, end)| first..end).collect()
}

/// A Rust file whose two inner lines are badly indented.
const CROOKED: &str = "fn f() {\n      a();\nb();\n}\n";

#[test]
fn with_true_a_save_reindents_only_the_lines_edited() {
    let mut editor = visiting_with("lib.rs", CROOKED, IndentOnSave::Edited);
    put_cursor(&mut editor, 0);
    // `b();` becomes `bc();`: only that line was edited.
    edit(&mut editor, 21..21, "c");
    assert_eq!(save(&mut editor), Ok(true));
    assert_eq!(text(&editor), "fn f() {\n      a();\n    bc();\n}\n");
    assert_eq!(editor.take_save_jobs().len(), 1);
}

#[test]
fn with_all_a_save_reindents_every_line_as_indent_region_does() {
    let mut editor = visiting_with("lib.rs", CROOKED, IndentOnSave::All);
    put_cursor(&mut editor, 0);
    edit(&mut editor, 0..0, "// x\n");
    assert_eq!(save(&mut editor), Ok(true));
    assert_eq!(text(&editor), "// x\nfn f() {\n    a();\n    b();\n}\n");
}

#[test]
fn with_false_nothing_is_reindented() {
    let mut editor = visiting_with("lib.rs", CROOKED, IndentOnSave::Off);
    put_cursor(&mut editor, 0);
    edit(&mut editor, 21..21, "c");
    assert_eq!(save(&mut editor), Ok(false));
    assert_eq!(text(&editor), "fn f() {\n      a();\nbc();\n}\n");
}

#[test]
fn a_mode_with_no_rules_to_reindent_by_is_not_reindented() {
    for name in ["notes.txt", "README.md", "config.yaml"] {
        let content = "a:\n      b\n";
        let mut editor = visiting_with(name, content, IndentOnSave::All);
        put_cursor(&mut editor, 0);
        edit(&mut editor, 0..0, "x");
        save(&mut editor).unwrap();
        assert_eq!(text(&editor), format!("x{content}"), "{name}");
    }
}

#[test]
fn the_lines_the_rules_keep_do_not_move() {
    // The inside of a raw string, and a heredoc's.
    let rust = "fn f() {\nlet s = r\"\n  one\n      two\n\";\n}\n";
    let mut editor = visiting_with("lib.rs", rust, IndentOnSave::All);
    put_cursor(&mut editor, 0);
    edit(&mut editor, 0..0, "\n");
    save(&mut editor).unwrap();
    assert_eq!(
        text(&editor),
        "\nfn f() {\n    let s = r\"\n  one\n      two\n\";\n}\n"
    );
    let bash = "f() {\ncat <<EOF\n  body\n      more\nEOF\n}\n";
    let mut editor = visiting_with("run.sh", bash, IndentOnSave::All);
    assert_eq!(editor.current().1.mode(), Mode::Bash);
    put_cursor(&mut editor, 0);
    edit(&mut editor, 0..0, "\n");
    save(&mut editor).unwrap();
    assert_eq!(
        text(&editor),
        "\nf() {\n  cat <<EOF\n  body\n      more\nEOF\n}\n"
    );
}

#[test]
fn a_blank_line_with_a_cursor_keeps_its_whitespace_and_others_are_emptied() {
    let content = "fn f() {\n    a();\n   \n    b();\n  \n}\n";
    let mut editor = visiting_with("lib.rs", content, IndentOnSave::All);
    put_cursor(&mut editor, 0);
    edit(&mut editor, 0..0, "\n");
    // On the first blank line, after its spaces.
    put_cursor(&mut editor, 21);
    save(&mut editor).unwrap();
    assert_eq!(text(&editor), "\nfn f() {\n    a();\n   \n    b();\n\n}\n");
    assert_eq!(editor.current().0.selections.primary().cursor, 21);
}

#[test]
fn a_cursor_in_the_text_keeps_its_place_in_it() {
    let mut editor = visiting_with("lib.rs", CROOKED, IndentOnSave::Edited);
    put_cursor(&mut editor, 0);
    edit(&mut editor, 21..21, "c");
    // Between `b` and `c`.
    put_cursor(&mut editor, 21);
    save(&mut editor).unwrap();
    let text = text(&editor);
    let cursor = editor.current().0.selections.primary().cursor;
    assert_eq!(&text[cursor..], "c();\n}\n");
}

#[test]
fn reindenting_comes_before_the_cleanup_which_cleans_a_line_it_changed() {
    // The line no one edited has trailing spaces; reindenting it makes it edited, and the
    // cleanup of the edited lines then cleans it too.
    let mut editor = visiting_with("lib.rs", "fn f() {\na();  \n}\n", IndentOnSave::All);
    editor.set_trim_whitespace(TrimOnSave::Edited);
    put_cursor(&mut editor, 0);
    edit(&mut editor, 0..0, "\n");
    save(&mut editor).unwrap();
    assert_eq!(text(&editor), "\nfn f() {\n    a();\n}\n");
}

#[test]
fn the_reindent_the_cleanup_and_the_final_newline_undo_as_one_step() {
    let mut editor = visiting_with("lib.rs", "fn f() {\na();  \n}", IndentOnSave::Edited);
    editor.set_trim_whitespace(TrimOnSave::Edited);
    put_cursor(&mut editor, 0);
    edit(&mut editor, 9..9, "b");
    save(&mut editor).unwrap();
    assert_eq!(text(&editor), "fn f() {\n    ba();\n}\n");
    editor.undo().unwrap();
    assert_eq!(text(&editor), "fn f() {\nba();  \n}");
}

#[test]
fn a_save_that_waits_for_the_cleanups_scan_joins_the_reindent_in_its_step() {
    let mut editor = visiting_with("lib.rs", "", IndentOnSave::All);
    editor.set_trim_whitespace(TrimOnSave::Edited);
    put_cursor(&mut editor, 0);
    let pasted = large_function();
    edit(&mut editor, 0..0, &pasted);
    assert_eq!(save(&mut editor), Ok(true));
    assert!(editor.take_save_jobs().is_empty());
    assert!(text(&editor).starts_with("fn f() {\n    x; \n"));
    let report = editor.take_trim_jobs().pop().unwrap().run();
    let went = editor.trim_reported(report).unwrap();
    assert_eq!(went.refused, None);
    assert!(text(&editor).starts_with("fn f() {\n    x;\n    x;\n"));
    assert_eq!(editor.take_save_jobs().len(), 1);
    // One step back to the paste.
    editor.undo().unwrap();
    assert_eq!(text(&editor), pasted);
}

#[test]
fn an_edit_while_the_scan_runs_keeps_the_reindent_a_step_of_its_own() {
    let mut editor = visiting_with("lib.rs", "", IndentOnSave::All);
    editor.set_trim_whitespace(TrimOnSave::Edited);
    put_cursor(&mut editor, 0);
    let pasted = large_function();
    edit(&mut editor, 0..0, &pasted);
    save(&mut editor).unwrap();
    let report = editor.take_trim_jobs().pop().unwrap().run();
    edit(&mut editor, 0..0, "// x\n");
    assert_eq!(editor.trim_reported(report), None);
    let report = editor.take_trim_jobs().pop().unwrap().run();
    editor.trim_reported(report).unwrap();
    assert_eq!(editor.take_save_jobs().len(), 1);
    // The cleanup, the person's edit, then the reindent: each its own step.
    editor.undo().unwrap();
    editor.undo().unwrap();
    assert!(text(&editor).starts_with("fn f() {\n    x; \n"));
    editor.undo().unwrap();
    assert_eq!(text(&editor), pasted);
}

#[test]
fn a_write_under_a_new_name_reindents_as_a_save_does() {
    let mut editor = visiting_with("lib.rs", CROOKED, IndentOnSave::Edited);
    put_cursor(&mut editor, 0);
    edit(&mut editor, 21..21, "c");
    editor.begin_undo_group();
    let wrote = editor.start_write(PathBuf::from("/nowhere/other.rs"), false);
    editor.end_undo_group();
    assert_eq!(wrote, Ok(true));
    assert_eq!(text(&editor), "fn f() {\n      a();\n    bc();\n}\n");
}

#[test]
fn a_reviews_reject_save_does_not_reindent() {
    let mut editor = visiting_with("lib.rs", CROOKED, IndentOnSave::All);
    put_cursor(&mut editor, 0);
    edit(&mut editor, 21..21, "c");
    let id = editor.window().buffer();
    assert_eq!(editor.start_save_of(id), Ok(false));
    assert_eq!(text(&editor), "fn f() {\n      a();\nbc();\n}\n");
}

#[test]
fn a_read_only_buffer_is_neither_saved_nor_reindented() {
    let mut buffer = Buffer::visiting(PathBuf::from("/nowhere/lib.rs"));
    let mut snapshot = decode_all(CROOKED.as_bytes(), TabWidth::default());
    snapshot.done = false;
    buffer.apply_load(snapshot);
    let mut editor = Editor::with_buffer(buffer);
    editor.set_indent_on_save(IndentOnSave::All);
    assert_eq!(
        save(&mut editor),
        Err(SaveRefused::ReadOnly(ReadOnly::Loading))
    );
    assert_eq!(text(&editor), CROOKED);
}

#[test]
fn tabs_from_the_indentation_setting_are_used() {
    // As an `.editorconfig` with `indent_style = tab` sets it.
    let mut editor = visiting_with("lib.rs", CROOKED, IndentOnSave::Edited);
    let id = editor.window().buffer();
    let tabs = Settings::new(8, Style::Tabs, 8).unwrap();
    editor.buffer_mut(id).unwrap().set_indent_settings(tabs);
    put_cursor(&mut editor, 0);
    edit(&mut editor, 21..21, "c");
    save(&mut editor).unwrap();
    assert_eq!(text(&editor), "fn f() {\n      a();\n\tbc();\n}\n");
}

#[test]
fn a_second_save_with_nothing_edited_reindents_nothing() {
    let mut editor = visiting_with("lib.rs", CROOKED, IndentOnSave::Edited);
    put_cursor(&mut editor, 0);
    edit(&mut editor, 21..21, "c");
    save(&mut editor).unwrap();
    let id = editor.window().buffer();
    editor.save_finished(id, editor.current().1.content_id(), stamp());
    // Edit the first line only: the second, still crooked, stays.
    edit(&mut editor, 0..0, "// x\n");
    save(&mut editor).unwrap();
    assert_eq!(text(&editor), "// x\nfn f() {\n      a();\n    bc();\n}\n");
}

#[test]
fn edited_ranges_give_the_rows_they_touch() {
    let rope = Rope::from("a\nbb\nccc\ndd\ne\n");
    // A word in row 1; row 2 inserted whole, at row 3's start, and with the start of row 3; a
    // deletion in row 4.
    assert_eq!(edited_runs(&rope, &ranges(&[(3, 4)])), ranges(&[(1, 2)]));
    assert_eq!(edited_runs(&rope, &ranges(&[(5, 9)])), ranges(&[(2, 3)]));
    assert_eq!(edited_runs(&rope, &ranges(&[(5, 10)])), ranges(&[(2, 4)]));
    assert_eq!(edited_runs(&rope, &ranges(&[(13, 13)])), ranges(&[(4, 5)]));
    // Rows next to each other are one run.
    assert_eq!(
        edited_runs(&rope, &[0..1, 3..4, 13..13]),
        ranges(&[(0, 2), (4, 5)])
    );
    assert_eq!(all_rows(&rope), ranges(&[(0, 5)]));
    assert_eq!(all_rows(&Rope::from("a")), ranges(&[(0, 1)]));
    assert!(all_rows(&Rope::from("")).is_empty());
}

#[test]
fn past_the_budget_the_rows_left_keep_their_indentation() {
    let rope = Rope::from("aaaa\n".repeat(100).as_str());
    // A row costs its five bytes and at least `LINE_COST`.
    let row = 5 + crate::indent::LINE_COST;
    assert_eq!(
        within_budget(&rope, ranges(&[(0, 100)]), row * 100),
        ranges(&[(0, 100)])
    );
    assert_eq!(
        within_budget(&rope, ranges(&[(0, 100)]), row * 10 + 1),
        ranges(&[(0, 10)])
    );
    assert_eq!(
        within_budget(&rope, ranges(&[(0, 5), (10, 20), (30, 40)]), row * 8),
        [0..5, 10..13]
    );
    assert!(within_budget(&rope, ranges(&[(0, 100)]), row - 1).is_empty());
}

#[test]
fn a_cursor_counts_at_either_end_of_a_range() {
    assert!(holds_cursor(&[3, 9], 9..12));
    assert!(holds_cursor(&[12], 9..12));
    assert!(!holds_cursor(&[3, 13], 9..12));
    assert!(!holds_cursor(&[], 0..0));
}

#[test]
fn a_mode_set_by_hand_is_the_one_reindented_by() {
    let mut editor = visiting_with("notes.txt", "fn f() {\na();\n}\n", IndentOnSave::Edited);
    let id = editor.window().buffer();
    editor.buffer_mut(id).unwrap().set_mode(Mode::Rust);
    put_cursor(&mut editor, 0);
    edit(&mut editor, 9..9, "b");
    save(&mut editor).unwrap();
    assert_eq!(text(&editor), "fn f() {\n    ba();\n}\n");
}
