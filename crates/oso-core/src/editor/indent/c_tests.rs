//! Tests of the keys in C and C++ (ADR 0215): `TAB` and `indent-region` by their rules, `RET`
//! after an opener and between brackets, typed closers, and the modes' default indentation.
//!
//! Must not depend on: `command` or `keymap`; the dispatcher's calls are written out here.

use super::languages_tests::{editor_with, ret, two};
use super::tests::{LIMIT, command, marked};
use crate::buffer::{BufferId, Mode};
use crate::editor::Editor;
use crate::selection::{Selection, SelectionSet};

/// An editor showing `text` in `mode` at two spaces, with all of it as the region.
fn whole(mode: Mode, text: &str) -> (Editor, BufferId) {
    let (mut editor, id) = editor_with(mode, two(), &format!("|{text}"));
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
fn tab_and_indent_region_reindent_c_and_cpp() {
    let (mut editor, id) = editor_with(Mode::Cpp, two(), "int f() {\n|x();\n}\n");
    command(&mut editor, Editor::indent_for_tab).unwrap();
    assert_eq!(marked(&editor, id), "int f() {\n  |x();\n}\n");
    let flat =
        "class A {\npublic:\nint f(int a,\nint b) {\nif (a)\nreturn b;\nelse\nreturn a;\n}\n};\n";
    let (mut editor, id) = whole(Mode::Cpp, flat);
    command(&mut editor, |editor| editor.indent_region(None, LIMIT)).unwrap();
    assert_eq!(
        text(&editor, id),
        concat!(
            "class A {\n",
            "public:\n",
            "  int f(int a,\n",
            "        int b) {\n",
            "    if (a)\n",
            "      return b;\n",
            "    else\n",
            "      return a;\n",
            "  }\n",
            "};\n",
        )
    );
    let (mut editor, id) = whole(
        Mode::C,
        "int main(void)\n{\nswitch (x) {\ncase 1:\nbreak;\n}\n}\n",
    );
    command(&mut editor, |editor| editor.indent_region(None, LIMIT)).unwrap();
    assert_eq!(
        text(&editor, id),
        "int main(void)\n{\n  switch (x) {\n  case 1:\n    break;\n  }\n}\n"
    );
}

#[test]
fn ret_after_openers_between_brackets_and_typed_closers() {
    for (before, after) in [
        ("int f() {|}", "int f() {\n  |\n}"),
        // As cc-mode, a `)` on its own line goes with the arguments.
        ("foo(|)", "foo(\n  |\n  )"),
        ("int a[] = {|};", "int a[] = {\n  |\n};"),
        ("if (a)|", "if (a)\n  |"),
        (
            "int f() {\n  if (a) {|\n}",
            "int f() {\n  if (a) {\n    |\n}",
        ),
    ] {
        for mode in [Mode::C, Mode::Cpp] {
            let (mut editor, id) = editor_with(mode, two(), before);
            ret(&mut editor);
            assert_eq!(marked(&editor, id), after, "{mode:?} {before:?}");
        }
    }
    let (mut editor, id) = editor_with(Mode::Cpp, two(), "int f() {\n  x();\n  }|");
    command(&mut editor, Editor::indent_typed_closers).unwrap();
    assert_eq!(marked(&editor, id), "int f() {\n  x();\n}|");
}

#[test]
fn c_and_cpp_indent_by_two_spaces_by_default() {
    let (editor, _) = editor_with(Mode::Cpp, two(), "|");
    assert_eq!(editor.mode_indent(Mode::C), two());
    assert_eq!(editor.mode_indent(Mode::Cpp), two());
}
