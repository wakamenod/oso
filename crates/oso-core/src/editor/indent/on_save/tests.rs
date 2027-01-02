//! The tests of `[save] indent` (ADR 0216): a save reindents the lines edited since the file
//! was read or saved, or every line, by the mode's rules, before the whitespace cleanup and in
//! one undo step with it, and never refuses.
//!
//! Must not depend on: threads or the file system; a test runs the cleanup's scan itself.

use std::path::PathBuf;

use super::{holds_cursor, row_count, rows_through, rows_within, touched};
use crate::buffer::{Buffer, Mode, ReadOnly};
use crate::display_map::TabWidth;
use crate::editor::TRIM_ON_THE_UI_THREAD;
use crate::editor::trim_tests::{edit, put_cursor, save, stamp, text, visiting};
use crate::editor::{Editor, IndentOnSave, SaveRefused, TrimOnSave};
use crate::indent::{LINE_LOOKBACK, Settings, Style};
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

/// A heredoc's text is data. A save reads from the first line, so a line in one that looks like an outer block, with
/// more before it than the rules look back, starts nothing; nor does a long word or the code in it end one.
#[test]
fn no_line_in_a_terraform_heredoc_moves_on_a_save() {
    let long = "W".repeat(40);
    for (word, filler) in [("EOT", 0), ("EOT", 30_000), (long.as_str(), 0)] {
        let data = format!(
            "{}resource \"a\" \"b\" {{\n c {{\n       d = [\n   \n}}\n ${{f(\n       g\n)}}\n{}   {word}x\n",
            "   x {\n".repeat(filler),
            " y }\n".repeat(filler),
        );
        assert!(filler == 0 || data.len() > 4 * LINE_LOOKBACK);
        let file = |lead: &str, data: &str, last: &str| {
            format!(
                "module \"m\" {{\n{lead}a = f(<<-{word}\n{data}   {word}\n{lead})\n{lead}{last} = 1\n}}\n"
            )
        };
        let crooked = file("     ", &data, "b");
        // Every line.
        let mut editor = visiting_with("main.tf", &crooked, IndentOnSave::All);
        put_cursor(&mut editor, 0);
        edit(&mut editor, 0..0, "\n");
        save(&mut editor).unwrap();
        let wanted = format!("\n{}", file("  ", &data, "b"));
        assert!(text(&editor) == wanted, "all, {filler}, {word}");
        // Those typed on alone: two in the heredoc, past the line that looks like a block, and the last argument.
        let mut editor = visiting_with("main.tf", &crooked, IndentOnSave::Edited);
        put_cursor(&mut editor, 0);
        for end in ["b = 1", "       g\n", "       d = ["] {
            let at = crooked.rfind(end).unwrap() + end.trim_end().len();
            edit(&mut editor, at..at, "z");
        }
        save(&mut editor).unwrap();
        let typed =
            (data.replace("       g\n", "       gz\n")).replace("       d = [", "       d = [z");
        let (head, _) = crooked.split_once("<<-").unwrap();
        let wanted = format!("{head}<<-{word}\n{typed}   {word}\n     )\n  b = 1z\n}}\n");
        assert!(text(&editor) == wanted, "edited, {filler}, {word}");
    }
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
    // It waits, as a save whose cleanup waits says.
    assert_eq!(save(&mut editor), Ok(false));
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
fn edited_ranges_touch_the_lines_they_reach() {
    let rope = Rope::from("a\nbb\nccc\ndd\ne\n");
    let mut leads = Vec::new();
    super::leads_of(&rope, 0..5, TabWidth::default(), Mode::Rust, &mut leads);
    let rows = |edited: &[std::ops::Range<usize>]| -> Vec<usize> {
        let touched = touched(&leads, edited, rope.len());
        (0..5).filter(|&row| touched[row]).collect()
    };
    // A word in row 1; row 2 inserted whole, at row 3's start, and with the start of row 3; a
    // deletion in row 4.
    assert_eq!(rows(&ranges(&[(3, 4)])), [1]);
    assert_eq!(rows(&ranges(&[(5, 9)])), [2]);
    assert_eq!(rows(&ranges(&[(5, 10)])), [2, 3]);
    assert_eq!(rows(&ranges(&[(13, 13)])), [4]);
    assert_eq!(rows(&[0..1, 3..4, 13..13]), [0, 1, 4]);
    // Ranges past the lines read are not looked at.
    leads.truncate(2);
    let touched = touched(&leads, &[3..4, 13..13], rope.len());
    assert_eq!(touched, [false, true]);
    assert_eq!(rows_through(&rope, &(5..9)), 3);
    assert_eq!(rows_through(&rope, &(5..10)), 4);
    assert_eq!(rows_through(&rope, &(14..14)), 5);
    assert_eq!(row_count(&rope), 5);
    assert_eq!(row_count(&Rope::from("a")), 1);
    assert_eq!(row_count(&Rope::from("")), 0);
}

#[test]
fn past_the_budget_the_rows_left_keep_their_indentation() {
    let rope = Rope::from("aaaa\n".repeat(100).as_str());
    // A row costs its five bytes and at least `LINE_COST`.
    let row = 5 + crate::indent::LINE_COST;
    assert_eq!(rows_within(&rope, 100, row * 100), 100);
    assert_eq!(rows_within(&rope, 100, row * 10 + 1), 10);
    assert_eq!(rows_within(&rope, 40, row * 100), 40);
    assert_eq!(rows_within(&rope, 100, row - 1), 0);
}

#[test]
fn with_all_lines_past_the_budget_keep_their_indentation() {
    // Past `REGION_LIMIT` of short lines, each wrong.
    let body = "x;\n".repeat(super::READ_LIMIT / (3 + crate::indent::LINE_COST) + 100);
    let content = format!("fn f() {{\n{body}}}\n");
    let mut editor = visiting_with("lib.rs", &content, IndentOnSave::All);
    put_cursor(&mut editor, 0);
    edit(&mut editor, 0..0, "\n");
    save(&mut editor).unwrap();
    let text = text(&editor);
    assert!(text.starts_with("\nfn f() {\n    x;\n"));
    assert!(
        text.ends_with("\nx;\nx;\n}\n"),
        "the end is past the budget"
    );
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

#[test]
fn an_edited_line_inside_a_raw_string_does_not_move() {
    // A column-0 `fn` inside the string looks like where code starts.
    let content = "fn t() {\n    let src = r#\"\nfn main() {\n  let x = 1;\n}\n\"#;\n}\n";
    let mut editor = visiting_with("lib.rs", content, IndentOnSave::Edited);
    put_cursor(&mut editor, 0);
    let one = content.find('1').unwrap();
    edit(&mut editor, one..one + 1, "2");
    save(&mut editor).unwrap();
    assert_eq!(text(&editor), content.replace('1', "2"));
}

#[test]
fn a_write_under_a_new_name_reindents_by_the_mode_the_buffer_has_before_it() {
    // Rust's rules, though the new name gives Markdown; the cleanup follows the new name.
    let mut editor = visiting_with("lib.rs", CROOKED, IndentOnSave::Edited);
    put_cursor(&mut editor, 0);
    edit(&mut editor, 21..21, "c");
    editor.begin_undo_group();
    let wrote = editor.start_write(PathBuf::from("/nowhere/notes.md"), false);
    editor.end_undo_group();
    assert_eq!(wrote, Ok(true));
    assert_eq!(text(&editor), "fn f() {\n      a();\n    bc();\n}\n");
    // A text file written as Rust is not reindented by this write.
    let mut editor = visiting_with("notes.txt", CROOKED, IndentOnSave::All);
    put_cursor(&mut editor, 0);
    edit(&mut editor, 21..21, "c");
    editor.begin_undo_group();
    editor
        .start_write(PathBuf::from("/nowhere/main.rs"), false)
        .unwrap();
    editor.end_undo_group();
    assert_eq!(text(&editor), "fn f() {\n      a();\nbc();\n}\n");
}

#[test]
fn a_makefile_s_save_gives_recipe_lines_their_tab() {
    let crooked = "a:\n    b\n  c\nD = e\n    F = g\n";
    let mut editor = visiting_with("Makefile", crooked, IndentOnSave::All);
    put_cursor(&mut editor, 0);
    edit(&mut editor, 0..0, "a");
    assert_eq!(save(&mut editor), Ok(true));
    assert_eq!(text(&editor), "aa:\n\tb\n\tc\nD = e\n    F = g\n");
    // Only the line edited, with `true`.
    let mut editor = visiting_with("Makefile", crooked, IndentOnSave::Edited);
    put_cursor(&mut editor, 0);
    edit(&mut editor, 12..12, "d");
    assert_eq!(save(&mut editor), Ok(true));
    assert_eq!(text(&editor), "a:\n    b\n\tcd\nD = e\n    F = g\n");
}

#[test]
fn a_dockerfile_s_save_follows_its_rules() {
    let mut editor = visiting_with("Dockerfile", "RUN a \\\nb\n  CMD c\n", IndentOnSave::All);
    put_cursor(&mut editor, 0);
    edit(&mut editor, 5..5, "a");
    assert_eq!(save(&mut editor), Ok(true));
    assert_eq!(text(&editor), "RUN aa \\\n    b\nCMD c\n");
}

#[test]
fn a_makefile_s_save_leaves_a_check_in_a_conditional() {
    let check = "all: a.o\n\nifndef VERSION\n  $(error VERSION is not set)\nendif\n";
    let mut editor = visiting_with("Makefile", check, IndentOnSave::All);
    put_cursor(&mut editor, 0);
    edit(&mut editor, 0..0, "b ");
    assert_eq!(save(&mut editor), Ok(false));
    assert_eq!(text(&editor), format!("b {check}"));
}

/// How many lines the save just queued says it reindented, the host having written it.
fn said_lines(editor: &mut Editor) -> usize {
    let job = editor.take_save_jobs().pop().unwrap();
    editor.save_finished(job.buffer, job.content, stamp());
    job.reindented
}

#[test]
fn a_save_counts_the_lines_it_reindented() {
    // Two lines move; the blank one is emptied, which is no move, and `}` is right.
    let content = "fn f() {\n      a();\n  \nb();\n}\n";
    for (on_save, lines) in [
        (IndentOnSave::All, 2),
        (IndentOnSave::Edited, 1),
        (IndentOnSave::Off, 0),
    ] {
        let mut editor = visiting_with("lib.rs", content, on_save);
        put_cursor(&mut editor, 0);
        let b = content.find("b()").unwrap();
        edit(&mut editor, b..b, "c");
        save(&mut editor).unwrap();
        assert_eq!(said_lines(&mut editor), lines, "{on_save:?}");
        // All is right now: the next save moves none.
        edit(&mut editor, 0..0, "// x\n");
        save(&mut editor).unwrap();
        assert_eq!(said_lines(&mut editor), 0, "{on_save:?}");
    }
    // Only a blank line emptied.
    let mut editor = visiting_with("lib.rs", "fn f() {\n  \n}\n", IndentOnSave::All);
    put_cursor(&mut editor, 0);
    edit(&mut editor, 0..0, "// x\n");
    assert_eq!(save(&mut editor), Ok(true));
    assert_eq!(said_lines(&mut editor), 0);
}

#[test]
fn a_save_after_the_undo_of_one_counts_the_lines_it_reindents_again() {
    for (on_save, lines) in [(IndentOnSave::All, 2), (IndentOnSave::Edited, 1)] {
        let mut editor = visiting_with("lib.rs", CROOKED, on_save);
        put_cursor(&mut editor, 0);
        edit(&mut editor, 21..21, "c");
        save(&mut editor).unwrap();
        assert_eq!(said_lines(&mut editor), lines, "{on_save:?}");
        editor.undo().unwrap();
        assert_eq!(text(&editor), "fn f() {\n      a();\nbc();\n}\n");
        save(&mut editor).unwrap();
        assert_eq!(said_lines(&mut editor), lines, "{on_save:?}");
    }
}

#[test]
fn a_save_that_waited_for_its_cleanup_counts_unless_something_came_between() {
    let waiting = || {
        let mut editor = visiting_with("lib.rs", "", IndentOnSave::All);
        editor.set_trim_whitespace(TrimOnSave::Edited);
        put_cursor(&mut editor, 0);
        edit(&mut editor, 0..0, &large_function());
        save(&mut editor).unwrap();
        editor
    };
    let goes_on = |editor: &mut Editor| {
        let report = editor.take_trim_jobs().pop().unwrap().run();
        editor.trim_reported(report)
    };
    let mut editor = waiting();
    goes_on(&mut editor).unwrap();
    assert_eq!(
        said_lines(&mut editor),
        super::MAX_CHANGED_LINES,
        "the most one save moves"
    );
    // Undone while the scan ran: what is written is not reindented.
    let mut editor = waiting();
    let job = editor.take_trim_jobs().pop().unwrap();
    editor.undo().unwrap();
    assert_eq!(editor.trim_reported(job.run()), None);
    goes_on(&mut editor).unwrap();
    assert_eq!(said_lines(&mut editor), 0);
}

#[test]
fn a_write_under_a_new_name_counts_too() {
    let mut editor = visiting_with("lib.rs", CROOKED, IndentOnSave::All);
    put_cursor(&mut editor, 0);
    edit(&mut editor, 21..21, "c");
    editor
        .start_write(PathBuf::from("/nowhere/other.rs"), false)
        .unwrap();
    assert_eq!(said_lines(&mut editor), 2);
}
