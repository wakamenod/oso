//! Tests of Org's native src indentation through the editor (ADR 0242): `TAB` and `RET` on src
//! code lines of an Org buffer and `C-M-\` over its blocks, by each language's rules and
//! setting, with several cursors, and undone in one step. What Org does around the language is checked against Emacs in
//! `indent/org_src/tests.rs`.
//!
//! Must not depend on: `command` or `keymap`; the dispatcher's calls are written out here.

use super::super::tests::{LIMIT, command, editor_in, marked};
use crate::buffer::{BufferId, Mode};
use crate::editor::Editor;
use crate::selection::{MarkActive, Selection, SelectionSet};

/// An Org editor showing `text`, with `content` columns of content indentation.
fn org(text: &str, content: usize) -> (Editor, BufferId) {
    let (mut editor, id) = editor_in(Mode::Org, text);
    editor.set_org_src_content_indentation(content);
    (editor, id)
}

fn tab(editor: &mut Editor) {
    command(editor, Editor::indent_for_tab).unwrap();
}

fn ret(editor: &mut Editor) {
    let done = command(editor, |editor| editor.newline("\n", 1, true, LIMIT));
    assert_eq!(done, Ok(true));
}

#[test]
fn tab_indents_a_code_line_by_its_language_and_the_block_by_its_base() {
    let cases = [
        (
            2,
            "#+begin_src sh\nif a; then\n|echo\nfi\n#+end_src\n",
            "#+begin_src sh\n  if a; then\n    |echo\n  fi\n#+end_src\n",
        ),
        (
            0,
            "#+begin_src sh\nif a; then\n|echo\nfi\n#+end_src\n",
            "#+begin_src sh\nif a; then\n  |echo\nfi\n#+end_src\n",
        ),
        // Go's own setting: a tab a level.
        (
            0,
            "#+begin_src go\nfunc f() {\n|x()\n}\n#+end_src\n",
            "#+begin_src go\nfunc f() {\n\t|x()\n}\n#+end_src\n",
        ),
        // A language with no mode: the line before's indentation.
        (
            0,
            "#+begin_src perl\nsub f {\n    a\n|b\n#+end_src\n",
            "#+begin_src perl\nsub f {\n    a\n    |b\n#+end_src\n",
        ),
        // Python: the deepest level the line could have (ADR 0347).
        (
            0,
            "#+begin_src python\ndef f():\n    a\n|b\n#+end_src\n",
            "#+begin_src python\ndef f():\n    a\n    |b\n#+end_src\n",
        ),
        // `-i`: no base; the code keeps where it is.
        (
            2,
            "#+begin_src sh -i\n    if a; then\n|echo\n    fi\n#+end_src\n",
            "#+begin_src sh -i\n    if a; then\n      |echo\n    fi\n#+end_src\n",
        ),
        // In an item, the base is the block's column and the content indentation.
        (
            0,
            "- item\n  #+begin_src sh\n  if a; then\n|echo\n  fi\n  #+end_src\n",
            "- item\n  #+begin_src sh\n  if a; then\n    |echo\n  fi\n  #+end_src\n",
        ),
        // The begin line keeps Org's own rule.
        (
            2,
            "* H\n  |#+begin_src sh\nx\n#+end_src\n",
            "* H\n|#+begin_src sh\nx\n#+end_src\n",
        ),
    ];
    for (content, before, after) in cases {
        let (mut editor, id) = org(before, content);
        tab(&mut editor);
        assert_eq!(marked(&editor, id), after, "{before:?} at {content}");
    }
}

#[test]
fn ret_in_a_block_indents_the_new_line_by_the_language() {
    let cases = [
        (
            0,
            "#+begin_src sh\nif a; then  |\nfi\n#+end_src\n",
            "#+begin_src sh\nif a; then\n  |\nfi\n#+end_src\n",
        ),
        (
            2,
            "#+begin_src sh|\n#+end_src\n",
            "#+begin_src sh\n  |\n#+end_src\n",
        ),
        // Out of an item, the text after the break is indented as the line's.
        (
            0,
            "#+begin_src sh\nif a; then  |  echo\nfi\n#+end_src\n",
            "#+begin_src sh\nif a; then\n  |echo\nfi\n#+end_src\n",
        ),
        // In one, the new line is indented as if empty, and the text comes after the cursor.
        (
            0,
            "- item\n  #+begin_src sh\n  if a; then |echo\n  fi\n  #+end_src\n",
            "- item\n  #+begin_src sh\n  if a; then\n    |echo\n  fi\n  #+end_src\n",
        ),
    ];
    for (content, before, after) in cases {
        let (mut editor, id) = org(before, content);
        ret(&mut editor);
        assert_eq!(marked(&editor, id), after, "{before:?} at {content}");
    }
}

#[test]
fn several_cursors_go_in_turn_and_one_undo_takes_all_back() {
    let before = "#+begin_src sh\n|if a; then\n|echo\n|fi\n#+end_src\nx\n";
    let (mut editor, id) = org(before, 2);
    tab(&mut editor);
    assert_eq!(
        marked(&editor, id),
        "#+begin_src sh\n  |if a; then\n    |echo\n  |fi\n#+end_src\nx\n"
    );
    command(&mut editor, Editor::undo).unwrap();
    assert_eq!(
        marked(&editor, id).replace('|', ""),
        before.replace('|', "")
    );
}

#[test]
fn an_org_buffer_out_of_src_blocks_keeps_orgs_rule() {
    let (mut editor, id) = org("* H\n|text\n", 2);
    tab(&mut editor);
    assert_eq!(marked(&editor, id), "* H\n|text\n");
    // Fundamental mode's buffers know no src blocks.
    let (mut editor, id) = editor_in(Mode::Fundamental, "#+begin_src sh\nif a; then\n|echo\n");
    command(&mut editor, Editor::indent_for_tab).unwrap();
    assert!(!marked(&editor, id).contains("  if"));
}

/// `C-M-\\` over the text from byte `from` to byte `to`, the mark at `from`.
fn indent_region(editor: &mut Editor, from: usize, to: usize) {
    let mut selection = Selection::at(to);
    selection.mark = Some(from);
    editor.windows[0].selections = SelectionSet::from_parts(vec![selection], 0).unwrap();
    editor.windows[0]
        .selections
        .set_mark_active(MarkActive::Active);
    command(editor, |editor| editor.indent_region(None, LIMIT)).unwrap();
}

/// The text of `id`, without cursors.
fn text(editor: &Editor, id: BufferId) -> String {
    marked(editor, id).replace('|', "")
}

#[test]
fn indent_region_takes_orgs_columns_then_the_whole_code_by_its_language() {
    let before = "* H\n  #+begin_src sh\nif a; then\necho\nfi\n    #+end_src\n";
    let (mut editor, id) = org(&format!("|{before}"), 2);
    indent_region(&mut editor, 0, before.len());
    assert_eq!(
        text(&editor, id),
        "* H\n#+begin_src sh\n  if a; then\n    echo\n  fi\n#+end_src\n"
    );
    command(&mut editor, Editor::undo).unwrap();
    assert_eq!(text(&editor, id), before);
}

#[test]
fn indent_region_from_inside_a_block_indents_all_its_code() {
    // A region over the `echo` line alone: Org indents the whole block's code, and leaves its
    // opening and closing lines as they are.
    let before = "#+begin_src sh\nif a; then\necho\nfi\n#+end_src\nx\n";
    let (mut editor, id) = org(&format!("|{before}"), 0);
    let from = before.find("echo").unwrap();
    indent_region(&mut editor, from, from + "echo\n".len());
    assert_eq!(
        text(&editor, id),
        "#+begin_src sh\nif a; then\n  echo\nfi\n#+end_src\nx\n"
    );
    // One that ends on the opening line does not reach the code.
    let before = "* H\n  #+begin_src sh\nif a; then\necho\n#+end_src\n";
    let (mut editor, id) = org(&format!("|{before}"), 0);
    indent_region(&mut editor, 0, before.find("sh").unwrap());
    assert_eq!(
        text(&editor, id),
        "* H\n#+begin_src sh\nif a; then\necho\n#+end_src\n"
    );
}

#[test]
fn indent_region_in_another_mode_knows_no_src_blocks() {
    let before = "#+begin_src sh\nif a; then\necho\n";
    let (mut editor, id) = editor_in(Mode::Bash, &format!("|{before}"));
    indent_region(&mut editor, 0, before.len());
    assert!(!text(&editor, id).contains("\n  if"));
}

#[test]
fn indent_region_moves_the_lines_org_moves_outside_it_too() {
    // From the corpus: Org shifts the list as a whole, its first line above the region too.
    // `probe` names no mode here, so its code takes Fundamental mode's rule.
    let before = "- item\n #+begin_src probe\n(a b)\n\t(\n      (a\n #+end_src\n\n";
    let (mut editor, id) = org(&format!("|{before}"), 0);
    let from = before.find(" #+begin").unwrap();
    indent_region(&mut editor, from, before.len());
    assert_eq!(
        text(&editor, id),
        "  - item\n    #+begin_src probe\n    (a b)\n    (\n    (a\n    #+end_src\n\n"
    );
    command(&mut editor, Editor::undo).unwrap();
    assert_eq!(text(&editor, id), before);
    // An example block moves as a whole, past the region's end too.
    let before = "  #+begin_example\n    x\n  #+end_example\n";
    let (mut editor, id) = org(&format!("|{before}"), 0);
    indent_region(&mut editor, 0, before.find('\n').unwrap());
    assert_eq!(text(&editor, id), "#+begin_example\n  x\n#+end_example\n");
}
