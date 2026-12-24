//! Tests of the keys in SQL (ADR 0348): `TAB` and `indent-region` by its rules, `RET` reindenting
//! a line it leaves that starts with a clause's or a block's word, and a typed closer.
//!
//! Must not depend on: `command` or `keymap`; the dispatcher's calls are written out here.

use super::languages_tests::{editor_with, ret};
use super::tests::{LIMIT, command, marked};
use crate::buffer::Mode;
use crate::editor::Editor;
use crate::indent::Settings;
use crate::selection::{Selection, SelectionSet};

#[test]
fn tab_and_indent_region_reindent_sql() {
    let four = Settings::default();
    let (mut editor, id) = editor_with(Mode::Sql, four, "SELECT\n|a\nFROM t;\n");
    command(&mut editor, Editor::indent_for_tab).unwrap();
    assert_eq!(marked(&editor, id), "SELECT\n    |a\nFROM t;\n");
    let flat = "CREATE TABLE t (\nid int\n);\nDO $$\nBEGIN\nIF a THEN\nb;\nEND IF;\nEND;\n$$;\n";
    let (mut editor, id) = editor_with(Mode::Sql, four, &format!("|{flat}"));
    let all = Selection {
        cursor: flat.len(),
        mark: Some(0),
        goal: None,
    };
    editor.windows[0].selections = SelectionSet::from_parts(vec![all], 0).unwrap();
    command(&mut editor, |editor| editor.indent_region(None, LIMIT)).unwrap();
    assert_eq!(
        editor.buffer(id).unwrap().text().to_string(),
        "CREATE TABLE t (\n    id int\n);\nDO $$\nBEGIN\n    IF a THEN\n        b;\n    END IF;\nEND;\n$$;\n"
    );
}

#[test]
fn ret_reindents_a_line_it_leaves_that_starts_with_a_clause_or_a_closing_word() {
    for (before, after) in [
        ("SELECT a\n    FROM t|", "SELECT a\nFROM t\n    |"),
        ("SELECT a\n    from t;|", "SELECT a\nfrom t;\n|"),
        (
            "DO $$\nBEGIN\n    a;\n    END;|",
            "DO $$\nBEGIN\n    a;\nEND;\n|",
        ),
        // No clause's word, nor one in a string.
        ("SELECT a,\n  b|", "SELECT a,\n  b\n    |"),
        ("SELECT 'a\n    FROM t|", "SELECT 'a\n    FROM t\n|"),
    ] {
        let (mut editor, id) = editor_with(Mode::Sql, Settings::default(), before);
        ret(&mut editor);
        assert_eq!(marked(&editor, id), after, "{before:?}");
    }
}
