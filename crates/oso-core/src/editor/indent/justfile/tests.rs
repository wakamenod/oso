//! Tests of the keys in a Justfile (ADR 0349): `RET`, `TAB` and `indent-region`, with recipes in
//! spaces and in TABs.
//!
//! Must not depend on: `command` or `keymap`; the dispatcher's calls are written out here.

use super::super::languages_tests::{editor_with, ret};
use super::super::tests::{LIMIT, command, marked};
use crate::buffer::Mode;
use crate::editor::Editor;
use crate::indent::{Settings, Style};
use crate::selection::{Selection, SelectionSet};

/// `before` after `key`.
fn after(before: &str, key: fn(&mut Editor)) -> String {
    let (mut editor, id) = editor_with(Mode::Just, Settings::default(), before);
    key(&mut editor);
    marked(&editor, id)
}

fn tab(editor: &mut Editor) {
    command(editor, Editor::indent_for_tab).unwrap();
}

#[test]
fn ret_starts_a_recipe_and_copies_its_own_indentation() {
    for (before, expected) in [
        ("a:|\n", "a:\n    |\n"),
        ("a: b|\n", "a: b\n    |\n"),
        ("a:\n  b|\n", "a:\n  b\n  |\n"),
        ("a:\n\tb|\n", "a:\n\tb\n\t|\n"),
        ("a:\n\t  b |c\n", "a:\n\t  b\n\t  |c\n"),
        ("a:\n  b\n    c|", "a:\n  b\n    c\n    |"),
        ("a := b|\n", "a := b\n|\n"),
        // Before a line's text, what follows keeps its place.
        ("a:\n|b:\n", "a:\n\n|b:\n"),
        ("a:\n\t|b\n", "a:\n\n\t|b\n"),
        ("a:\n  b\n|\nc:", "a:\n  b\n\n|\nc:"),
        // Brackets and strings.
        ("a := (|)", "a := (\n    |\n)"),
        ("a := '''|\n", "a := '''\n|\n"),
        ("a := `b|\n`", "a := `b\n|\n`"),
        ("a:|\nb:\n\tc|\n", "a:\n    |\nb:\n\tc\n\t|\n"),
    ] {
        assert_eq!(after(before, ret), expected, "{before:?}");
    }
}

#[test]
fn ret_far_down_copies_the_line_s_own_tabs() {
    let far = "c := d\n".repeat(20_000);
    assert_eq!(
        after(&format!("{far}a:\n\tb|"), ret),
        format!("{far}a:\n\tb\n\t|")
    );
}

#[test]
fn tab_takes_a_line_to_its_recipe_s_indentation() {
    for (before, expected) in [
        ("a:\n|", "a:\n    |"),
        ("a:\n|b", "a:\n    |b"),
        ("a:\n  b|", "a:\n    b|"),
        ("a:\n\tb\n|\n", "a:\n\tb\n\t|\n"),
        ("a:\n\tb\n c|\n", "a:\n\tb\n\tc|\n"),
        // As wide as the TAB, in spaces.
        ("a:\n\tb\n        c|\n", "a:\n\tb\n\tc|\n"),
        ("a := (\n|b\n)", "a := (\n    |b\n)"),
    ] {
        assert_eq!(after(before, tab), expected, "{before:?}");
    }
    for same in [
        // The next recipe's header, perhaps.
        "a:\n  b\n|c:",
        "a:\n  b\n      c|",
        "a:\n  b|\n",
        "a := b|",
        "a := b\n|",
        "a := '''\n|b\n'''",
    ] {
        let expected = if same == "a:\n  b|\n" {
            "a:\n    b|\n"
        } else {
            same
        };
        assert_eq!(after(same, tab), expected, "{same:?}");
    }
}

#[test]
fn tab_with_the_setting_s_tabs() {
    let tabs = Settings::new(8, Style::Tabs, 8).unwrap();
    let (mut editor, id) = editor_with(Mode::Just, tabs, "a:\n|\nb:\n  c\n|");
    tab(&mut editor);
    assert_eq!(marked(&editor, id), "a:\n\t|\nb:\n  c\n  |");
}

#[test]
fn indent_region_moves_only_lines_in_brackets() {
    let text = "a := (\nb\n  )\nc:\n  d\n e\nf\n      g\n";
    let (mut editor, id) = editor_with(Mode::Just, Settings::default(), &format!("|{text}"));
    let all = Selection {
        cursor: text.len(),
        mark: Some(0),
        goal: None,
    };
    editor.windows[0].selections = SelectionSet::from_parts(vec![all], 0).unwrap();
    command(&mut editor, |editor| editor.indent_region(None, LIMIT)).unwrap();
    assert_eq!(
        editor.buffer(id).unwrap().text().to_string(),
        "a := (\n    b\n)\nc:\n  d\n e\nf\n      g\n"
    );
}
