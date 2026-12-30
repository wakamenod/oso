//! Tests of the keys in OCaml (ADR 0378): `TAB` and `indent-region` by its rules, and `RET` reindenting a line
//! it leaves that starts with `|`, `end` or their kin, which typing them does not move.
//!
//! Must not depend on: `command` or `keymap`; the dispatcher's calls are written out here.

use super::super::edit_tests::set_at;
use super::languages_tests::{ret, two};
use super::tests::{LIMIT, command};
use crate::buffer::{Buffer, BufferId, Mode};
use crate::editor::Editor;
use crate::selection::{Selection, SelectionSet};

/// An editor in OCaml showing `marked` with the cursor at its `¦`, as `|` is OCaml's own.
fn at(marked: &str) -> (Editor, BufferId) {
    let cursor = marked.find('¦').unwrap();
    let mut buffer = Buffer::from_text("t", &marked.replace('¦', ""));
    assert!(buffer.set_mode(Mode::Ocaml));
    buffer.set_indent_settings(two());
    let mut editor = Editor::with_buffer(buffer);
    editor.windows[0].selections = set_at(&[cursor]);
    let id = editor.window().buffer();
    (editor, id)
}

fn marked(editor: &Editor, id: BufferId) -> String {
    let mut text = editor.buffer(id).unwrap().text().to_string();
    text.insert(editor.windows[0].selections.primary().cursor, '¦');
    text
}

#[test]
fn tab_and_indent_region_reindent_ocaml() {
    let (mut editor, id) = at("let f x =\n¦g x\n");
    command(&mut editor, Editor::indent_for_tab).unwrap();
    assert_eq!(marked(&editor, id), "let f x =\n  ¦g x\n");
    let flat = "module M = struct\nlet f x =\nmatch x with\n| 0 ->\n1\n| _ -> 2\nend\n";
    let (mut editor, id) = at(&format!("¦{flat}"));
    let all = Selection {
        cursor: flat.len(),
        mark: Some(0),
        goal: None,
    };
    editor.windows[0].selections = SelectionSet::from_parts(vec![all], 0).unwrap();
    command(&mut editor, |editor| editor.indent_region(None, LIMIT)).unwrap();
    assert_eq!(
        editor.buffer(id).unwrap().text().to_string(),
        "module M = struct\n  let f x =\n    match x with\n    | 0 ->\n        1\n    | _ -> 2\nend\n"
    );
}

#[test]
fn ret_puts_right_a_line_it_leaves_that_starts_with_a_closing_word() {
    let cases = [
        (
            "let f x =\n  match x with\n  | 0 -> 1\n    | _ ->¦",
            "let f x =\n  match x with\n  | 0 -> 1\n  | _ ->\n      ¦",
        ),
        (
            "module M = struct\n  let x = 1\n  end¦",
            "module M = struct\n  let x = 1\nend\n¦",
        ),
        (
            "let f x =\n  let y =\n    x\n    in¦",
            "let f x =\n  let y =\n    x\n  in\n  ¦",
        ),
        (
            "let f x =\n  if x then\n    1\n    else¦",
            "let f x =\n  if x then\n    1\n  else\n    ¦",
        ),
        // One already in place, one the cursor splits, and a longer word stay.
        (
            "let f x =\n  g x;\n  en¦d",
            "let f x =\n  g x;\n  en\n    ¦d",
        ),
        (
            "let f x =\n  g x;\n    ending¦",
            "let f x =\n  g x;\n    ending\n    ¦",
        ),
    ];
    for (before, after) in cases {
        let (mut editor, id) = at(before);
        ret(&mut editor);
        assert_eq!(marked(&editor, id), after, "{before:?}");
    }
}

/// The lines are typed one by one with `RET`, and nothing is put right by hand.
#[test]
fn code_typed_line_by_line_stands_where_it_should() {
    let text = "\
let rec sum list =
  match list with
  | [] -> 0
  | x :: rest ->
      let tail = sum rest in
      if x > 0 then
        x + tail
      else
        tail
";
    let mut typed = "¦".to_owned();
    for line in text.lines() {
        let line = format!("{}¦", line.trim_start());
        let (mut editor, id) = at(&typed.replace('¦', &line));
        ret(&mut editor);
        typed = marked(&editor, id);
    }
    assert_eq!(typed.trim_end_matches(['¦', ' ', '\n']), text.trim_end());
}
