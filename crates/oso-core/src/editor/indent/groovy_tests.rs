//! Tests of the keys in Groovy (ADR 0363): `TAB` by its rules, `RET` between brackets and after a
//! line that goes on, and a typed closer.
//!
//! Must not depend on: `command` or `keymap`; the dispatcher's calls are written out here.

use super::languages_tests::{editor_with, ret};
use super::tests::{command, marked};
use crate::buffer::Mode;
use crate::editor::Editor;
use crate::indent::{Settings, Style};

#[test]
fn tab_reindents_a_groovy_line() {
    let cases = [
        ("def f() {\n|a()\n}\n", "def f() {\n    |a()\n}\n"),
        ("a\n|.b()\n", "a\n    |.b()\n"),
        ("a 'b',\n|'c'\n", "a 'b',\n    |'c'\n"),
        ("if (a)\n    b()\n    |else\n", "if (a)\n    b()\n|else\n"),
    ];
    for (before, after) in cases {
        let (mut editor, id) = editor_with(Mode::Groovy, Settings::default(), before);
        command(&mut editor, Editor::indent_for_tab).unwrap();
        assert_eq!(marked(&editor, id), after);
    }
}

#[test]
fn ret_between_brackets_and_after_a_line_that_goes_on() {
    let cases = [
        ("class A {|}", "class A {\n    |\n}"),
        ("  f(|)", "  f(\n      |\n  )"),
        ("f { x ->|\n}", "f { x ->\n    |\n}"),
        ("def a =|", "def a =\n    |"),
        ("f(a,|)", "f(a,\n    |)"),
        ("f()|", "f()\n|"),
    ];
    for (before, after) in cases {
        let (mut editor, id) = editor_with(Mode::Groovy, Settings::default(), before);
        ret(&mut editor);
        assert_eq!(marked(&editor, id), after);
    }
}

#[test]
fn a_buffer_at_two_spaces_goes_on_two_in() {
    let two = Settings::new(2, Style::Spaces, 8).unwrap();
    let (mut editor, id) = editor_with(Mode::Groovy, two, "class A {\n  def a =|");
    ret(&mut editor);
    assert_eq!(marked(&editor, id), "class A {\n  def a =\n    |");
}

#[test]
fn a_typed_closer_first_on_its_line_goes_under_its_opener() {
    let before = "class A {\n    def f() {\n        a()\n        }|";
    let (mut editor, id) = editor_with(Mode::Groovy, Settings::default(), before);
    command(&mut editor, Editor::indent_typed_closers).unwrap();
    assert_eq!(
        marked(&editor, id),
        "class A {\n    def f() {\n        a()\n    }|"
    );
}
