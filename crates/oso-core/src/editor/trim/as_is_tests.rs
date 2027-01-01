//! The tests of a buffer saved as it is (ADR 0384): in CSV mode no setting changes a byte of a save.
//!
//! Must not depend on: threads or the file system; a test reads the jobs a save leaves.

use std::path::PathBuf;

use super::super::trim_tests::{edit, save, stamp, text, visiting};
use super::super::{Editor, IndentOnSave, TrimOnSave};
use crate::buffer::Mode;

/// Trailing tabs, which part empty fields, blanks, blank rows at the end, CRLF, and no end of the last line.
const ROWS: &str = "a\tb\t\t\r\n  1\t \t\t\r\n\r\n\t\t\t\r\n \t";

/// An editor visiting `content` with all that a save may do to a text turned on, for every mode.
fn with_all_on(name: &str, content: &str) -> Editor {
    let mut editor = visiting(name, content);
    editor.set_trim_whitespace(TrimOnSave::All);
    editor.set_indent_on_save(IndentOnSave::All);
    editor.set_format_on_save(vec![Mode::Csv, Mode::Fundamental]);
    editor
}

#[test]
fn a_save_of_csv_writes_the_text_as_it_is_with_every_setting_on() {
    for name in ["a.tsv", "a.csv", "a.TAB"] {
        let mut editor = with_all_on(name, ROWS);
        let id = editor.window().buffer();
        assert_eq!(editor.current().1.mode(), Mode::Csv);
        assert!(!editor.formats_on_save(id));
        // An edit on a line with blanks at its end.
        edit(&mut editor, 0..1, "x");
        let edited = ROWS.replacen('a', "x", 1);
        assert_eq!(save(&mut editor), Ok(false), "{name}");
        let jobs = editor.take_save_jobs();
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].text.to_string(), edited, "{name}");
        assert_eq!(text(&editor), edited, "{name}");
        editor.save_finished(id, editor.current().1.content_id(), stamp());
    }
}

#[test]
fn a_write_under_a_name_of_csv_writes_the_text_as_it_is_too() {
    for (from, to) in [("a.txt", "b.tsv"), ("a.tsv", "b.txt")] {
        let mut editor = with_all_on(from, ROWS);
        let to = PathBuf::from("/nowhere").join(to);
        assert_eq!(editor.start_write(to, false), Ok(false), "{from}");
        let jobs = editor.take_save_jobs();
        assert_eq!(jobs[0].text.to_string(), ROWS, "{from}");
    }
}

/// `RET` takes no blanks away and adds none, and the command that cleans on purpose does.
#[test]
fn a_new_line_keeps_the_blanks_and_the_command_cleans_them() {
    let mut editor = with_all_on("a.tsv", "  a\t\t\n");
    super::super::trim_tests::put_cursor(&mut editor, 4);
    assert_eq!(editor.newline("\n", 1, true, usize::MAX), Ok(true));
    assert_eq!(text(&editor), "  a\t\n\t\n");
    assert_eq!(editor.delete_trailing_whitespace(), Ok(true));
    assert_eq!(text(&editor), "  a\n");
}
