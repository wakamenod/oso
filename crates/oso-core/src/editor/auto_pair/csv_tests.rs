//! Tests of `"` and `TAB` typed in CSV mode (ADR 0384).
//!
//! Must not depend on: `command` or `keymap`.

use super::tests::{after, editor_in, marked};
use crate::buffer::Mode;
use crate::csv::Separator;
use crate::editor::Editor;

#[test]
fn a_quote_pairs_at_a_field_s_start_alone() {
    // The text, what is typed at the cursor, and what it leaves.
    let cases = [
        ("a,b\n|,2\n", "\"", "a,b\n\"|\",2\n"),
        ("a,b\n1,|\n", "\"x, y\"", "a,b\n1,\"x, y\"|\n"),
        // An inch, and a quote in a quoted field, which is two.
        ("a,b\n1,|\n", "5\" pipe", "a,b\n1,5\" pipe|\n"),
        (
            "a,b\n1,|\n",
            "\"say \"\"hi\"\"\"",
            "a,b\n1,\"say \"\"hi\"\"\"|\n",
        ),
        // Before a word it goes in alone, as elsewhere.
        ("a,b\n1,|x\n", "\"", "a,b\n1,\"|x\n"),
        ("a;b\n1;|\n", "\"", "a;b\n1;\"|\"\n"),
        // After a comma in a quoted field, on its first line or a later one.
        ("a,b\n1,\"x,| y\"\n", "\"", "a,b\n1,\"x,\"| y\"\n"),
        ("a,b\n1,\"x\n,| y\"\n", "\"", "a,b\n1,\"x\n,\"| y\"\n"),
        ("a,b\n1,\"x\n| y\"\n", "\"", "a,b\n1,\"x\n\"| y\"\n"),
        // At several cursors, each by its own field.
        (
            "a,b,c\n|,\"x,| y\",|\n",
            "\"",
            "a,b,c\n\"|\",\"x,\"| y\",\"|\"\n",
        ),
        // A comma parts nothing here.
        ("a;b\n1,|\n", "\"", "a;b\n1,\"|\n"),
    ];
    for (text, keys, expected) in cases {
        assert_eq!(after(Mode::Csv, text, keys), expected, "{text:?} {keys:?}");
    }
    assert_eq!(after(Mode::Fundamental, "1,5| \n", "\""), "1,5\"|\" \n");
}

#[test]
fn tab_puts_a_tab_where_one_parts_the_fields_and_blanks_elsewhere() {
    let (mut editor, id) = editor_in(Mode::Csv, "a\tb\n1|\n|2\n");
    let choose = |editor: &mut Editor, separator| {
        let buffer = editor.buffer_mut(id).unwrap();
        assert!(buffer.choose_separator(Some(separator)));
    };
    choose(&mut editor, Separator::Tab);
    editor.indent_for_tab().unwrap();
    assert_eq!(marked(&editor, id), "a\tb\n1\t|\n\t|2\n");
    choose(&mut editor, Separator::Comma);
    editor.indent_for_tab().unwrap();
    let text = marked(&editor, id);
    assert!(
        text.starts_with("a\tb\n1\t ") && !text.contains("\t\t"),
        "{text:?}"
    );
}
