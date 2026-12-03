//! Tests of the keys in Bash (ADR 0215): `TAB` and `indent-region` by its rules, `RET`
//! reindenting a line it leaves that starts with a closing word, `RET` between brackets, and
//! typed closers. The mode's two spaces are `buffer::mode`'s test.
//!
//! Must not depend on: `command` or `keymap`; the dispatcher's calls are written out here.

use super::languages_tests::{editor_with, ret, two};
use super::tests::{LIMIT, command, marked};
use crate::buffer::{BufferId, Mode};
use crate::editor::Editor;
use crate::selection::{Selection, SelectionSet};

/// An editor showing `text` in Bash at two spaces, with all of it as the region.
fn whole(text: &str) -> (Editor, BufferId) {
    let (mut editor, id) = editor_with(Mode::Bash, two(), &format!("|{text}"));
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
fn tab_and_indent_region_reindent_bash() {
    let (mut editor, id) = editor_with(Mode::Bash, two(), "f() {\n|x\n}\n");
    command(&mut editor, Editor::indent_for_tab).unwrap();
    assert_eq!(marked(&editor, id), "f() {\n  |x\n}\n");
    let flat = "for a in \"$@\"; do\ncase $a in\n-v)\nv=1\n;;\nesac\nif [ -n \"$v\" ]; then\necho \"$a\" &&\nwc -c\nfi\ndone\n";
    let (mut editor, id) = whole(flat);
    command(&mut editor, |editor| editor.indent_region(None, LIMIT)).unwrap();
    assert_eq!(
        text(&editor, id),
        concat!(
            "for a in \"$@\"; do\n",
            "  case $a in\n",
            "    -v)\n",
            "      v=1\n",
            "      ;;\n",
            "  esac\n",
            "  if [ -n \"$v\" ]; then\n",
            "    echo \"$a\" &&\n",
            "      wc -c\n",
            "  fi\n",
            "done\n",
        )
    );
}

#[test]
fn ret_reindents_a_line_it_leaves_that_starts_with_a_closing_word() {
    let cases = [
        ("if a; then\n  b\n  fi|", "if a; then\n  b\nfi\n|"),
        ("if a; then\n  b\n  else|", "if a; then\n  b\nelse\n  |"),
        ("while a\n  do|", "while a\ndo\n  |"),
        (
            "for a in b; do\n  c\n  done|",
            "for a in b; do\n  c\ndone\n|",
        ),
        (
            "case a in\n  b)\n    c\n    esac|",
            "case a in\n  b)\n    c\nesac\n|",
        ),
        // A line already in place, and a word that only starts like one, stay.
        ("if a; then\n  b\nfi|", "if a; then\n  b\nfi\n|"),
        ("if a; then\n  find|", "if a; then\n  find\n  |"),
    ];
    for (before, after) in cases {
        let (mut editor, id) = editor_with(Mode::Bash, two(), before);
        ret(&mut editor);
        assert_eq!(marked(&editor, id), after, "{before:?}");
    }
    // In a heredoc's body, the line stays.
    let before = "cat <<EOF\n    fi|\nEOF\n";
    let (mut editor, id) = editor_with(Mode::Bash, two(), before);
    ret(&mut editor);
    assert_eq!(marked(&editor, id), "cat <<EOF\n    fi\n|\nEOF\n");
}

#[test]
fn ret_between_brackets_and_typed_closers_in_bash() {
    for (before, after) in [
        ("f() {|}", "f() {\n  |\n}"),
        ("x=$(|)", "x=$(\n  |\n)"),
        ("a=(|)", "a=(\n  |\n)"),
    ] {
        let (mut editor, id) = editor_with(Mode::Bash, two(), before);
        ret(&mut editor);
        assert_eq!(marked(&editor, id), after, "{before:?}");
    }
    let (mut editor, id) = editor_with(Mode::Bash, two(), "f() {\n  x\n  }|");
    command(&mut editor, Editor::indent_typed_closers).unwrap();
    assert_eq!(marked(&editor, id), "f() {\n  x\n}|");
}
