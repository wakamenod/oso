//! Tests of the keys on a literate file's lines (ADR 0375, step 7): `RET` with its `>`, `TAB` and `DEL` behind it,
//! typed closers, comments, a region's shift and joined lines.
//!
//! Must not depend on: `command` or `keymap`; the dispatcher's calls are written out here.

use super::super::languages_tests::{command, editor_in, marked, ret};
use crate::buffer::{Mode, Replacement};
use crate::editor::{CommentError, Editor};

const LIMIT: usize = 1 << 20;

fn after(before: &str, key: fn(&mut Editor)) -> String {
    let (mut editor, id) = editor_in(Mode::LiterateHaskell, before);
    key(&mut editor);
    marked(&editor, id)
}

fn dwim(editor: &mut Editor) {
    command(editor, |editor| editor.comment_dwim(LIMIT)).unwrap();
}

#[test]
fn ret_starts_a_line_with_the_mark_of_the_one_it_leaves() {
    for (before, expected) in [
        ("> main = do|", "> main = do\n>   |"),
        (">main = do|", ">main = do\n>  |"),
        (">\tmain = do|", ">\tmain = do\n>\t  |"),
        ("> f = a| b", "> f = a\n>   |b"),
        ("> f = [|]", "> f = [\n>   |\n> ]"),
        // An empty line of code keeps no blank, and the next has its place.
        ("> f = a\n> |", "> f = a\n>\n> |"),
        (">|", ">\n> |"),
        // A line pushed down whole keeps its place, and from before the `>` it goes with it.
        ("> f = do\n>   a\n>   |b", "> f = do\n>   a\n>\n>   |b"),
        ("> f = do\n|>   a", "> f = do\n\n|>   a"),
        // Prose, and a block, have no mark.
        ("Some prose|", "Some prose\n|"),
        ("Prose (|)", "Prose (\n|)"),
        ("\\begin{code}\nf = do|", "\\begin{code}\nf = do\n  |"),
        ("\\begin{code}\nf = [|]", "\\begin{code}\nf = [\n  |\n]"),
    ] {
        assert_eq!(after(before, ret), expected, "{before:?}");
    }
}

#[test]
fn ret_with_a_count_makes_empty_lines_of_code() {
    let three = |editor: &mut Editor| {
        assert!(command(editor, |editor| editor.newline("\n", 3, true, LIMIT)).unwrap());
    };
    assert_eq!(after("> f = do|", three), "> f = do\n>\n>\n>   |");
    assert_eq!(after("prose|", three), "prose\n\n\n|");
}

#[test]
fn tab_cycles_behind_the_mark() {
    let (mut editor, id) = editor_in(Mode::LiterateHaskell, "> f = do\n>   a\n> |where");
    let mut seen = Vec::new();
    for _ in 0..4 {
        command(&mut editor, Editor::indent_for_tab).unwrap();
        seen.push(marked(&editor, id).rsplit_once('\n').unwrap().1.to_owned());
    }
    assert_eq!(
        seen,
        [">   |where", ">     |where", "> |where", ">   |where"]
    );
}

#[test]
fn tab_in_prose_goes_to_the_tab_stops() {
    let tab = |editor: &mut Editor| command(editor, Editor::indent_for_tab).unwrap();
    assert_eq!(
        after("> f = do\n\n|prose", tab),
        "> f = do\n\n        |prose"
    );
}

#[test]
fn del_goes_one_place_outwards_up_to_the_mark() {
    let (mut editor, id) = editor_in(Mode::LiterateHaskell, "> f = do\n>   |a");
    let to_level = editor.deletes_to_level();
    let edits: Vec<_> = (to_level.iter().flatten())
        .map(|(range, text)| Replacement {
            range: range.clone(),
            text,
        })
        .collect();
    command(&mut editor, |editor| editor.apply_edits(id, &edits)).unwrap();
    assert_eq!(marked(&editor, id), "> f = do\n> |a");
    // At the mark it deletes as everywhere.
    assert_eq!(editor.deletes_to_level(), [None]);
}

#[test]
fn a_typed_closer_goes_under_its_opener() {
    let closers = |editor: &mut Editor| command(editor, Editor::indent_typed_closers).unwrap();
    let (mut haskell, id) = editor_in(Mode::Haskell, "f = [\n  a\n    ]|");
    closers(&mut haskell);
    let plain = marked(&haskell, id);
    let literate = plain.replace("f =", "> f =").replace('\n', "\n> ");
    assert_eq!(after("> f = [\n>   a\n>     ]|", closers), literate);
}

#[test]
fn comments_go_behind_the_mark_and_prose_has_none() {
    assert_eq!(after("> f = a|", dwim), "> f = a -- |");
    assert_eq!(after("> f = do\n>   |", dwim), "> f = do\n>   -- |");
    let line = |editor: &mut Editor| {
        command(editor, |editor| editor.comment_line(1, LIMIT)).unwrap();
    };
    assert_eq!(after("> |f = a\n> b", line), "> -- f = a\n> |b");
    assert_eq!(after("> -- |f = a\n> b", line), "> f = a\n> |b");
    // Of several lines, those of prose stay.
    let all = |editor: &mut Editor| {
        command(editor, |editor| editor.comment_line(4, LIMIT)).unwrap();
    };
    assert_eq!(
        after("> |f = a\n\nprose\n>   b\n", all),
        "> -- f = a\n\nprose\n> --   b\n|"
    );
    for prose in ["pro|se", "|", "\\begin{code}|\na\n\\end{code}"] {
        let (mut editor, id) = editor_in(Mode::LiterateHaskell, prose);
        assert_eq!(
            editor.comment_dwim(LIMIT),
            Err(CommentError::NoSyntax),
            "{prose:?}"
        );
        assert_eq!(marked(&editor, id), prose);
    }
}

#[test]
fn a_joined_line_and_the_first_character_are_behind_the_mark() {
    let join = |editor: &mut Editor| {
        command(editor, |editor| editor.delete_indentation(false)).unwrap();
    };
    assert_eq!(after("> f =\n>   |a", join), "> f =| a");
    assert_eq!(after(">\n> |a", join), ">|a");
    let first = |editor: &mut Editor| {
        editor.back_to_indentation();
    };
    assert_eq!(after("> f = do\n>   a b|", first), "> f = do\n>   |a b");
}
