//! Tests of the keys in Swift (ADR 0346): `TAB` by its rules, `RET` between brackets and after a
//! line that goes on, and a typed closer.
//!
//! Must not depend on: `command` or `keymap`; the dispatcher's calls are written out here.

use super::languages_tests::{editor_with, ret};
use super::tests::{command, marked};
use crate::buffer::Mode;
use crate::editor::Editor;
use crate::indent::Settings;

#[test]
fn tab_reindents_a_swift_line() {
    let cases = [
        ("f {\n|a()\n}\n", "f {\n    |a()\n}\n"),
        ("let x =\n|1\n", "let x =\n    |1\n"),
        ("VStack {\n}\n    |.bold()\n", "VStack {\n}\n|.bold()\n"),
        (
            "switch a {\n    |case .b:\n}\n",
            "switch a {\n|case .b:\n}\n",
        ),
    ];
    for (before, after) in cases {
        let (mut editor, id) = editor_with(Mode::Swift, Settings::default(), before);
        command(&mut editor, Editor::indent_for_tab).unwrap();
        assert_eq!(marked(&editor, id), after);
    }
}

#[test]
fn ret_between_brackets_and_after_a_line_that_goes_on() {
    let cases = [
        ("VStack {|}", "VStack {\n    |\n}"),
        ("  f(|)", "  f(\n      |\n  )"),
        ("let a = [|]", "let a = [\n    |\n]"),
        ("let a =|", "let a =\n    |"),
        ("f()|", "f()\n|"),
    ];
    for (before, after) in cases {
        let (mut editor, id) = editor_with(Mode::Swift, Settings::default(), before);
        ret(&mut editor);
        assert_eq!(marked(&editor, id), after);
    }
}

#[test]
fn a_typed_closer_first_on_its_line_goes_under_its_opener() {
    let before = "f {\n    g(\n        a\n        )|";
    let (mut editor, id) = editor_with(Mode::Swift, Settings::default(), before);
    command(&mut editor, Editor::indent_typed_closers).unwrap();
    assert_eq!(marked(&editor, id), "f {\n    g(\n        a\n    )|");
}
