//! Tests of the keys in Dart (ADR 0343): `TAB` and `indent-region` by its rules, `RET` between
//! brackets and after a line that goes on, and a typed closer.
//!
//! Must not depend on: `command` or `keymap`; the dispatcher's calls are written out here.

use super::languages_tests::{editor_with, ret, two};
use super::tests::{command, marked};
use crate::buffer::Mode;
use crate::editor::Editor;

#[test]
fn tab_reindents_a_dart_line() {
    let cases = [
        ("f() {\n|a();\n}\n", "f() {\n  |a();\n}\n"),
        ("x =\n|1;\n", "x =\n    |1;\n"),
        ("a\n      |..b()\n", "a\n  |..b()\n"),
        (
            "switch (a) {\n|case 1:\n}\n",
            "switch (a) {\n  |case 1:\n}\n",
        ),
    ];
    for (before, after) in cases {
        let (mut editor, id) = editor_with(Mode::Dart, two(), before);
        command(&mut editor, Editor::indent_for_tab).unwrap();
        assert_eq!(marked(&editor, id), after);
    }
}

#[test]
fn ret_between_brackets_and_after_a_line_that_goes_on() {
    let cases = [
        ("f() {|}", "f() {\n  |\n}"),
        ("  f(|)", "  f(\n    |\n  )"),
        ("a = [|];", "a = [\n  |\n];"),
        ("a =|", "a =\n    |"),
        ("f();|", "f();\n|"),
    ];
    for (before, after) in cases {
        let (mut editor, id) = editor_with(Mode::Dart, two(), before);
        ret(&mut editor);
        assert_eq!(marked(&editor, id), after);
    }
}

#[test]
fn a_typed_closer_first_on_its_line_goes_under_its_opener() {
    let (mut editor, id) = editor_with(Mode::Dart, two(), "f() {\n  g(\n    a,\n    )|");
    command(&mut editor, Editor::indent_typed_closers).unwrap();
    assert_eq!(marked(&editor, id), "f() {\n  g(\n    a,\n  )|");
}
