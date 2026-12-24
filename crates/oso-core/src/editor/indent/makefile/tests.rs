//! Tests of a Makefile's keys (ADR 0349): `RET`, `TAB`, `M-i` and `C-x TAB` around the TAB of a
//! recipe line, whatever the indentation setting says.
//!
//! Must not depend on: `command` or `keymap`; the dispatcher's calls are written out here.

use super::super::languages_tests::{LIMIT, command, editor_with, marked, ret};
use crate::buffer::Mode;
use crate::editor::{Editor, Shift};
use crate::indent::{Settings, Style};
use crate::selection::{MarkActive, Selection, SelectionSet};

/// `before` after `key`, the same with every setting.
fn after(before: &str, key: fn(&mut Editor)) -> String {
    let mut results = [
        (4, Style::Spaces, 8),
        (2, Style::Spaces, 4),
        (8, Style::Tabs, 8),
    ]
    .map(|(size, style, tab)| {
        let settings = Settings::new(size, style, tab).unwrap();
        let (mut editor, id) = editor_with(Mode::Makefile, settings, before);
        key(&mut editor);
        marked(&editor, id)
    })
    .into_iter();
    let first = results.next().unwrap();
    assert!(results.all(|other| other == first), "{before:?}");
    first
}

fn tab(editor: &mut Editor) {
    command(editor, Editor::indent_for_tab).unwrap();
}

#[test]
fn ret_starts_a_recipe_line_with_its_tab() {
    let cases = [
        // After a rule, and after a recipe line, with what follows its TAB.
        ("a: b|\n", "a: b\n\t|\n"),
        ("a: b \\\n   c|", "a: b \\\n   c\n\t|"),
        ("a:\n\tb|\n", "a:\n\tb\n\t|\n"),
        ("a:\n\t  b|", "a:\n\t  b\n\t  |"),
        ("a:\n\tb |c", "a:\n\tb\n\t|c"),
        // A line typed with spaces is a recipe's too.
        ("a:\n    b|", "a:\n    b\n\t|"),
        // Joined lines copy the line before's, and the next command its first line's.
        ("a:\n\tb \\|", "a:\n\tb \\\n\t|"),
        ("a:\n\tb \\\n\t   c \\|", "a:\n\tb \\\n\t   c \\\n\t   |"),
        ("a:\n\tb \\\n\t   c|", "a:\n\tb \\\n\t   c\n\t|"),
        ("A = b \\|", "A = b \\\n|"),
        ("A = b \\\n    c \\|", "A = b \\\n    c \\\n    |"),
        ("A = b \\\n    c|", "A = b \\\n    c\n|"),
        // The way out of a recipe.
        ("a:\n\tb\n\t|\nc", "a:\n\tb\n\n|\nc"),
        ("a:\n\tb\n|", "a:\n\tb\n\n|"),
        // Neither a special target's nor a variable's line starts one.
        (".PHONY: a|", ".PHONY: a\n|"),
        ("a: B = c|", "a: B = c\n|"),
        ("a:\n\tb\nC = d|", "a:\n\tb\nC = d\n|"),
        ("ifdef A\n  B = c|", "ifdef A\n  B = c\n  |"),
        // A `define`'s body and a file with a prefix of its own keep what they have.
        ("define A\nb:|", "define A\nb:\n|"),
        ("define A\n  b|", "define A\n  b\n  |"),
        (".RECIPEPREFIX = >\na:|", ".RECIPEPREFIX = >\na:\n|"),
        // Before a line's text, it only pushes the line down.
        ("a:\n|\tb", "a:\n\n\t|b"),
        ("a:\n\t|b", "a:\n\n\t|b"),
        ("a:\n|b:", "a:\n\n|b:"),
        // Every cursor.
        ("a:|\n\tb|\n", "a:\n\t|\n\tb\n\t|\n"),
    ];
    for (before, expected) in cases {
        assert_eq!(after(before, ret), expected, "{before:?}");
    }
}

#[test]
fn ret_with_no_electric_indent_only_breaks_the_line() {
    let plain = |editor: &mut Editor| {
        command(editor, |editor| editor.newline("\n", 1, false, LIMIT)).unwrap();
    };
    assert_eq!(after("a:|", plain), "a:\n|");
}

#[test]
fn tab_gives_a_recipe_line_the_tab_it_lacks() {
    let cases = [
        ("a:\n|b", "a:\n\t|b"),
        ("a:\n    b|c", "a:\n\tb|c"),
        ("a:\n  |  b", "a:\n\t|b"),
        ("a:\n|", "a:\n\t|"),
        ("a:\n\tb\n|\nc:\n", "a:\n\tb\n\t|\nc:\n"),
        ("a:\n\tb \\\n|c", "a:\n\tb \\\n\t|c"),
        ("a:|\n|b\n", "a:|\n\t|b\n"),
    ];
    for (before, expected) in cases {
        assert_eq!(after(before, tab), expected, "{before:?}");
    }
    // A cursor in the indentation goes past it, and nothing else changes.
    assert_eq!(after("a:\n|\t  b", tab), "a:\n\t  |b");
    for same in [
        "a:\n\tb|",
        "a:\n\t|",
        "a:\n\t    b|",
        "a|:\n\tb",
        "a:\n\tb \\\n  |c",
        "|",
        "A = |b",
        "a:\n\tb\n  C = |d",
        "a:\nifdef B|\n",
        "define A\n|b\nendef",
        ".RECIPEPREFIX = >\na:\n|b",
    ] {
        assert_eq!(after(same, tab), same, "{same:?}");
    }
}

#[test]
fn m_i_inserts_a_tab() {
    let key = |editor: &mut Editor| command(editor, Editor::tab_to_tab_stop).unwrap();
    assert_eq!(after("A|b| = c", key), "A\t|b\t| = c");
}

/// `text`, all of it a region, shifted by `key` with four spaces a level.
fn shifted(text: &str, key: fn(&mut Editor)) -> String {
    let settings = Settings::new(4, Style::Spaces, 8).unwrap();
    let (mut editor, id) = editor_with(Mode::Makefile, settings, &format!("|{text}"));
    let whole = Selection {
        cursor: text.len(),
        mark: Some(0),
        goal: None,
    };
    let mut set = SelectionSet::from_parts(vec![whole], 0).unwrap();
    set.set_mark_active(MarkActive::Active);
    editor.windows[0].selections = set;
    key(&mut editor);
    editor.buffer(id).unwrap().text().to_string()
}

#[test]
fn a_shift_moves_what_follows_a_recipes_tab() {
    let right = |editor: &mut Editor| {
        command(editor, |e| {
            e.indent_rigidly_to_tab_stop(Shift::Right, LIMIT)
        })
        .unwrap();
    };
    let left = |editor: &mut Editor| {
        command(editor, |e| e.indent_rigidly_to_tab_stop(Shift::Left, LIMIT)).unwrap();
    };
    assert_eq!(shifted("\ta\n\t  b\n", right), "\t    a\n\t      b\n");
    assert_eq!(shifted("\t    a\n\t      b\n", left), "\ta\n\t  b\n");
    // Never past the TAB, however far.
    assert_eq!(shifted("\ta\n", left), "\ta\n");
    let far = |editor: &mut Editor| {
        command(editor, |e| e.indent_rigidly(-99, LIMIT)).unwrap();
    };
    assert_eq!(shifted("a:\n\t  b\n   C = d\n", far), "a:\n\tb\nC = d\n");
    // A line with no TAB never gets one.
    let eight = |editor: &mut Editor| {
        command(editor, |e| e.indent_rigidly(8, LIMIT)).unwrap();
    };
    assert_eq!(shifted("C = d\n", eight), "        C = d\n");
    // `C-u N C-M-\` leaves the TAB too.
    let column = |editor: &mut Editor| {
        command(editor, |e| e.indent_region(Some(2), LIMIT)).unwrap();
    };
    assert_eq!(shifted("\t   a\nB = c\n", column), "\ta\n  B = c\n");
}
