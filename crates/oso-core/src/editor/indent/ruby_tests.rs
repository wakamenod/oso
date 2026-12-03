//! Tests of the keys in Ruby (ADR 0215): `TAB` and `indent-region` by its rules, `RET`
//! reindenting a line it leaves that starts with `end` or a middle word, `RET` between
//! brackets, typed closers, and the mode's default indentation.
//!
//! Must not depend on: `command` or `keymap`; the dispatcher's calls are written out here.

use super::languages_tests::{editor_with, ret, two};
use super::tests::{LIMIT, command, marked};
use crate::buffer::{BufferId, Mode};
use crate::editor::Editor;
use crate::selection::{Selection, SelectionSet};

/// An editor showing `text` in Ruby at two spaces, with all of it as the region.
fn whole(text: &str) -> (Editor, BufferId) {
    let (mut editor, id) = editor_with(Mode::Ruby, two(), &format!("|{text}"));
    let all = Selection {
        cursor: text.len(),
        mark: Some(0),
        goal: None,
    };
    editor.windows[0].selections = SelectionSet::from_parts(vec![all], 0).unwrap();
    (editor, id)
}

fn text(editor: &Editor, id: BufferId) -> String {
    editor.buffer(id).unwrap().text().to_string()
}

#[test]
fn tab_and_indent_region_reindent_ruby() {
    let (mut editor, id) = editor_with(Mode::Ruby, two(), "def f\n|x\nend\n");
    command(&mut editor, Editor::indent_for_tab).unwrap();
    assert_eq!(marked(&editor, id), "def f\n  |x\nend\n");
    let flat = "class A\ndef f(a,\nb)\nif a\nb\nelse\nc\nend\nend\nend\n";
    let (mut editor, id) = whole(flat);
    command(&mut editor, |editor| editor.indent_region(None, LIMIT)).unwrap();
    assert_eq!(
        text(&editor, id),
        "class A\n  def f(a,\n        b)\n    if a\n      b\n    else\n      c\n    end\n  end\nend\n"
    );
}

#[test]
fn ret_reindents_a_line_it_leaves_that_starts_with_a_closing_word() {
    let cases = [
        ("def f\n  x\n  end|", "def f\n  x\nend\n|"),
        ("if a\n  b\n  else|", "if a\n  b\nelse\n  |"),
        (
            "case a\n  when 1\n    b\n    when 2|",
            "case a\n  when 1\n    b\nwhen 2\n  |",
        ),
        // A chain's call after the cursor goes on from the statement the `end` closes.
        (
            "x.each do\n  y\n  end|.size",
            "x.each do\n  y\nend\n  |.size",
        ),
        // A line already in place, and one whose closing word the cursor splits, stay.
        ("def f\n  x\nend|", "def f\n  x\nend\n|"),
        ("def f\n  x\n  en|d", "def f\n  x\n  en\n  |d"),
        ("def f\n  x\n  ending|", "def f\n  x\n  ending\n  |"),
    ];
    for (before, after) in cases {
        let (mut editor, id) = editor_with(Mode::Ruby, two(), before);
        ret(&mut editor);
        assert_eq!(marked(&editor, id), after, "{before:?}");
    }
    // At two cursors, in one undo step.
    let before = "def f\n  if a\n    b\n    end|\n  end|";
    let (mut editor, id) = editor_with(Mode::Ruby, two(), before);
    ret(&mut editor);
    assert_eq!(
        marked(&editor, id),
        "def f\n  if a\n    b\n  end\n  |\nend\n|"
    );
    command(&mut editor, Editor::undo).unwrap();
    assert_eq!(text(&editor, id), before.replace('|', ""));
}

#[test]
fn ret_leaves_a_closing_word_alone_where_the_rules_keep_the_line() {
    // In a heredoc's body, and with `electric-indent-mode` off.
    let before = "x = <<~EOS\n    end|\nEOS\n";
    let (mut editor, id) = editor_with(Mode::Ruby, two(), before);
    ret(&mut editor);
    assert_eq!(marked(&editor, id), "x = <<~EOS\n    end\n|\nEOS\n");
    let (mut editor, id) = editor_with(Mode::Ruby, two(), "def f\n  x\n  end|");
    let done = command(&mut editor, |editor| editor.newline("\n", 1, false, LIMIT));
    assert_eq!(done, Ok(true));
    assert_eq!(marked(&editor, id), "def f\n  x\n  end\n|");
    // Nor in another mode.
    let (mut editor, id) = editor_with(Mode::Swift, two(), "  end|");
    ret(&mut editor);
    assert_eq!(marked(&editor, id), "  end\n  |");
}

#[test]
fn ret_between_brackets_and_typed_closers_in_ruby() {
    for (before, after) in [
        ("x = {|}", "x = {\n  |\n}"),
        ("foo(|)", "foo(\n  |\n)"),
        ("a = [|]", "a = [\n  |\n]"),
        ("a.each {|}", "a.each {\n  |\n}"),
    ] {
        let (mut editor, id) = editor_with(Mode::Ruby, two(), before);
        ret(&mut editor);
        assert_eq!(marked(&editor, id), after, "{before:?}");
    }
    let (mut editor, id) = editor_with(Mode::Ruby, two(), "x = [\n  1,\n    ]|");
    command(&mut editor, Editor::indent_typed_closers).unwrap();
    assert_eq!(marked(&editor, id), "x = [\n  1,\n]|");
}

#[test]
fn ruby_indents_by_two_spaces_by_default() {
    let (editor, _) = editor_with(Mode::Ruby, two(), "|");
    assert_eq!(editor.mode_indent(Mode::Ruby), two());
}

/// What `RET` could insert counts the line it leaves, which its reindenting may indent as
/// deep as a new line: a limit that covers only the new lines refuses it, changing nothing.
#[test]
fn ret_s_limit_counts_the_line_it_leaves() {
    use crate::indent::MAX_COLUMN;
    let new_lines = 2 * (1 + MAX_COLUMN) + 1;
    let (mut editor, id) = editor_with(Mode::Ruby, two(), "if a\n  b\n  end|");
    let done = command(&mut editor, |editor| {
        editor.newline("\n", 1, true, new_lines)
    });
    assert_eq!(done, Ok(false));
    assert_eq!(marked(&editor, id), "if a\n  b\n  end|");
    let done = command(&mut editor, |editor| {
        editor.newline("\n", 1, true, new_lines + MAX_COLUMN)
    });
    assert_eq!(done, Ok(true));
    assert_eq!(marked(&editor, id), "if a\n  b\nend\n|");
}
