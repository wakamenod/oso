//! Tests of Haskell's keys (ADR 0375): `RET` and the lines it pushes down, `TAB`'s cycle, `DEL`'s
//! levels, that nothing moves a line with text, and Org's blocks.
//!
//! Must not depend on: `command` or `keymap`; the dispatcher's calls are written out here.

use super::languages_tests::{command, editor_in, marked, ret};
use crate::buffer::{Mode, Replacement};
use crate::editor::{Editor, IndentOnSave};

fn after(before: &str, key: fn(&mut Editor)) -> String {
    let (mut editor, id) = editor_in(Mode::Haskell, before);
    key(&mut editor);
    marked(&editor, id)
}

/// What `DEL` does where [`Editor::deletes_to_level`] answers.
fn del(editor: &mut Editor) {
    let to_level = editor.deletes_to_level();
    let edits: Vec<_> = (to_level.iter().flatten())
        .map(|(range, text)| Replacement {
            range: range.clone(),
            text,
        })
        .collect();
    let id = editor.window().buffer();
    command(editor, |editor| editor.apply_edits(id, &edits)).unwrap();
}

#[test]
fn ret_offers_a_place_and_keeps_what_the_text_means() {
    let cases = [
        ("main = do|", "main = do\n  |"),
        ("main = do\n  a|", "main = do\n  a\n  |"),
        ("f = a| b", "f = a\n  |b"),
        ("f = [|]", "f = [\n  |\n]"),
        // A line pushed down whole keeps its place.
        ("f = do\n  a\n|  b\n", "f = do\n  a\n\n  |b\n"),
        ("f = do\n  a\n|b = c\n", "f = do\n  a\n\n|b = c\n"),
        // The line it leaves stays, whatever it starts with.
        ("f = a\n      where|", "f = a\n      where\n        |"),
    ];
    for (before, expected) in cases {
        assert_eq!(after(before, ret), expected, "{before:?}");
    }
}

#[test]
fn tab_cycles_through_the_places() {
    let (mut editor, id) = editor_in(Mode::Haskell, "f = do\n  a\n|where");
    let mut seen = Vec::new();
    for _ in 0..4 {
        command(&mut editor, Editor::indent_for_tab).unwrap();
        seen.push(marked(&editor, id).rsplit_once('\n').unwrap().1.to_owned());
    }
    assert_eq!(seen, ["  |where", "    |where", "|where", "  |where"]);
}

#[test]
fn del_goes_one_place_outwards() {
    let text = "f = do\n  if a\n    then do\n      b\n      |c";
    let (mut editor, id) = editor_in(Mode::Haskell, text);
    let mut seen = Vec::new();
    for _ in 0..3 {
        // From one block's items to those of the block around: the `then`'s column has none.
        del(&mut editor);
        seen.push(marked(&editor, id).rsplit_once('\n').unwrap().1.to_owned());
    }
    assert_eq!(seen, ["  |c", "|c", "|c"]);
    // In the text and in a string it deletes as everywhere.
    for text in ["f = a|", "f = \"\"\"\n  |a"] {
        let (editor, _) = editor_in(Mode::Haskell, text);
        assert!(
            editor.deletes_to_level().iter().all(Option::is_none),
            "{text}"
        );
    }
}

/// On a save, blank lines are emptied and no other changes; nor does a typed closer move its line.
#[test]
fn nothing_moves_a_line_with_text() {
    let text = "f = do\n      a\n   \n      where\n b = [ c\n , d\n    ]|";
    let (mut editor, id) = editor_in(Mode::Haskell, text);
    editor.set_indent_on_save(IndentOnSave::All);
    editor.reindent_for_save(id);
    assert_eq!(marked(&editor, id), text.replace("   \n   ", "\n   "));
    let closer = |editor: &mut Editor| command(editor, Editor::indent_typed_closers).unwrap();
    assert_eq!(after(text, closer), text);
}

#[test]
fn org_blocks_have_the_same_keys() {
    let org = |body: &str| format!("#+begin_src haskell\n{body}\n#+end_src\n");
    let (mut editor, id) = editor_in(Mode::Org, &org("  f = do|"));
    ret(&mut editor);
    assert_eq!(marked(&editor, id), org("  f = do\n    |"));
    let (mut editor, id) = editor_in(Mode::Org, &org("  f = a\n|where"));
    command(&mut editor, Editor::indent_for_tab).unwrap();
    assert_eq!(marked(&editor, id), org("  f = a\n    |where"));
}
