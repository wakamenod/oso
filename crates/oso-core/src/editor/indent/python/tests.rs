//! Tests of Python's keys (ADR 0347): `RET`, the clauses it places and the lines it pushes
//! down, `TAB`'s cycle, `DEL`'s levels, typed closers, a region and a save, and Org's blocks.
//!
//! Must not depend on: `command` or `keymap`; the dispatcher's calls are written out here.

use super::super::languages_tests::{LIMIT, command, editor_in, marked, ret};
use crate::buffer::{Mode, Replacement};
use crate::editor::{Editor, IndentOnSave};
use crate::indent::{Settings, Style};

fn after(before: &str, key: fn(&mut Editor)) -> String {
    let (mut editor, id) = editor_in(Mode::Python, before);
    key(&mut editor);
    marked(&editor, id)
}

fn tab(editor: &mut Editor) {
    command(editor, Editor::indent_for_tab).unwrap();
}

/// What `DEL` does where [`Editor::deletes_to_level`] answers: nothing elsewhere.
fn del(editor: &mut Editor) {
    let to_level = editor.deletes_to_level();
    let edits: Vec<_> = to_level
        .iter()
        .flatten()
        .map(|(range, text)| Replacement {
            range: range.clone(),
            text,
        })
        .collect();
    let id = editor.window().buffer();
    command(editor, |editor| editor.apply_edits(id, &edits)).unwrap();
}

#[test]
fn ret_starts_a_line_by_the_statement_before() {
    let cases = [
        ("def f():|", "def f():\n    |"),
        ("def f():\n    return|", "def f():\n    return\n|"),
        ("def f(|):", "def f(\n    |\n):"),
        ("x = {|}", "x = {\n    |\n}"),
        ("foo(a,| b)", "foo(a,\n    |b)"),
        ("x = '''a |b", "x = '''a \n|b"),
    ];
    for (before, expected) in cases {
        assert_eq!(after(before, ret), expected, "{before:?}");
    }
}

#[test]
fn ret_before_a_lines_text_keeps_its_indentation() {
    let cases = [
        ("if a:\n    b\n|c\n", "if a:\n    b\n\n|c\n"),
        ("if a:\n    b\n|    c\n", "if a:\n    b\n\n    |c\n"),
        (
            "if a:\n    if b:\n        c\n    |d\n",
            "if a:\n    if b:\n        c\n\n    |d\n",
        ),
        // A blank line is no text to keep.
        ("if a:\n|\n", "if a:\n\n    |\n"),
    ];
    for (before, expected) in cases {
        assert_eq!(after(before, ret), expected, "{before:?}");
    }
}

#[test]
fn ret_puts_the_clause_it_leaves_at_its_block() {
    let cases = [
        ("if a:\n    b\n    else:|", "if a:\n    b\nelse:\n    |"),
        (
            "for a in b:\n    if c:\n        d\n        else:|",
            "for a in b:\n    if c:\n        d\n    else:\n        |",
        ),
        // One at a block that can take it stays, though not the nearest.
        (
            "for a in b:\n    if c:\n        d\nelse:|",
            "for a in b:\n    if c:\n        d\nelse:\n    |",
        ),
        (
            "match a:\n    case 1:\n        b\n        case 2:|",
            "match a:\n    case 1:\n        b\n    case 2:\n        |",
        ),
        // Nothing takes it, or it is no clause.
        ("x\n    else:|", "x\n    else:\n        |"),
        (
            "if a:\n    b\n    elsewhere|",
            "if a:\n    b\n    elsewhere\n    |",
        ),
        (
            "match a:\n    case 1:\n        case = 1|",
            "match a:\n    case 1:\n        case = 1\n        |",
        ),
    ];
    for (before, expected) in cases {
        assert_eq!(after(before, ret), expected, "{before:?}");
    }
}

#[test]
fn tab_cycles_from_the_deepest_level_out() {
    let (mut editor, id) = editor_in(Mode::Python, "class A:\n    def f(self):\n        a\n|b");
    let mut seen = Vec::new();
    for _ in 0..4 {
        tab(&mut editor);
        seen.push(marked(&editor, id).rsplit_once('\n').unwrap().1.to_owned());
    }
    assert_eq!(seen, ["        |b", "    |b", "|b", "        |b"]);
    // From between levels, to the deepest.
    assert_eq!(after("if a:\n    b\n  |c", tab), "if a:\n    b\n    |c");
    // A clause goes only where a block takes it, a bracket's line to its one place, and a
    // string's nowhere.
    assert_eq!(
        after("if a:\n    b\n    |else:", tab),
        "if a:\n    b\n|else:"
    );
    assert_eq!(after("foo(\n|b", tab), "foo(\n    |b");
    assert_eq!(after("foo(\n    |b", tab), "foo(\n    |b");
    assert_eq!(after("x = '''\n  |b", tab), "x = '''\n  |b");
}

#[test]
fn del_in_the_indentation_goes_back_a_level() {
    let cases = [
        ("if a:\n    if b:\n        |", "if a:\n    if b:\n    |"),
        ("if a:\n    if b:\n    |", "if a:\n    if b:\n|"),
        ("if a:\n    if b:\n       |c", "if a:\n    if b:\n    |c"),
        // Past the deepest, to the deepest.
        ("if a:\n    b\n         |", "if a:\n    b\n    |"),
        ("if a:\n    foo(\n        |", "if a:\n    foo(\n    |"),
        // Each cursor by its own line.
        (
            "if a:\n    |b\n    if c:\n        |d",
            "if a:\n|b\n    if c:\n    |d",
        ),
        // A tab across the level leaves spaces.
        ("if a:\n    b\n\t|c", "if a:\n    b\n    |c"),
    ];
    for (before, expected) in cases {
        assert_eq!(after(before, del), expected, "{before:?}");
    }
    // As everywhere: in the text, at a line's start, in a string and in another mode.
    for (mode, text) in [
        (Mode::Python, "if a:\n    b|"),
        (Mode::Python, "if a:\n|    b"),
        (Mode::Python, "x = '''\n    |b"),
        (Mode::Ruby, "if a\n    |b"),
    ] {
        let (editor, _) = editor_in(mode, text);
        assert!(
            editor.deletes_to_level().iter().all(Option::is_none),
            "{text}"
        );
    }
    // Two cursors in one line's indentation: only the first goes back.
    let (editor, _) = editor_in(Mode::Python, "if a:\n  |  |b");
    let answers = editor.deletes_to_level();
    assert!(answers[0].is_some() && answers[1].is_none());
}

#[test]
fn indentation_of_tabs_goes_back_a_tab() {
    let (mut editor, id) = editor_in(Mode::Python, "if a:\n\tif b:\n\t\t|c");
    let tabs = Settings::new(8, Style::Tabs, 8).unwrap();
    editor.buffer_mut(id).unwrap().set_indent_settings(tabs);
    del(&mut editor);
    assert_eq!(marked(&editor, id), "if a:\n\tif b:\n\t|c");
    tab(&mut editor);
    tab(&mut editor);
    assert_eq!(marked(&editor, id), "if a:\n\tif b:\n\t\t|c");
}

#[test]
fn a_region_a_save_and_a_typed_closer_move_only_what_goes_on() {
    let text = "|if a:\n b(\n1,\n   )\n   # c\nelse:\n  d\n";
    let set = "if a:\n b(\n     1,\n )\n   # c\nelse:\n  d\n";
    let (mut editor, id) = editor_in(Mode::Python, text);
    editor.set_indent_on_save(IndentOnSave::All);
    editor.reindent_for_save(id);
    assert_eq!(editor.buffer(id).unwrap().text().to_string(), set);
    let (mut editor, id) = editor_in(Mode::Python, text);
    let end = editor.buffer(id).unwrap().text().len();
    let window = editor.current_mut().0;
    window.selections.update(|selection| {
        selection.mark = Some(end);
        Ok::<(), ()>(())
    });
    command(&mut editor, |editor| editor.indent_region(None, LIMIT)).unwrap();
    assert_eq!(editor.buffer(id).unwrap().text().to_string(), set);

    let closer = |editor: &mut Editor| command(editor, Editor::indent_typed_closers).unwrap();
    assert_eq!(after("foo(\n    1\n    )|", closer), "foo(\n    1\n)|");
}

#[test]
fn org_blocks_take_the_deepest_level() {
    let org = |body: &str| format!("#+begin_src python\n{body}\n#+end_src\n");
    let (mut editor, id) = editor_in(Mode::Org, &org("  if a:\n|b"));
    tab(&mut editor);
    assert_eq!(marked(&editor, id), org("  if a:\n      |b"));
    let (mut editor, id) = editor_in(Mode::Org, &org("  if a:|"));
    ret(&mut editor);
    assert_eq!(marked(&editor, id), org("  if a:\n      |"));
}
