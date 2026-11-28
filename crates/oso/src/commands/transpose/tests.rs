//! Tests of the transposes: a line's end and the buffer's edges as Emacs's, display clusters,
//! Japanese words, several cursors, N, a negative N and 0 (ADR 0190, step 9).
//!
//! Must not depend on: winit, the GPU or `bindings`.

use oso_core::command::{Args, Effects, Reach};
use oso_core::editor::Editor;
use oso_core::selection::{Selection, SelectionSet};

use crate::commands::registry;
use crate::commands::tests::{cursor, editor, run};

/// Puts a cursor at each of `cursors`, the first the primary, with no mark.
fn place(editor: &mut Editor, cursors: &[usize]) {
    let selections = cursors.iter().map(|&at| Selection::at(at)).collect();
    editor.current_mut().0.selections = SelectionSet::from_parts(selections, 0).unwrap();
}

/// An editor on `text` with a cursor at each of `cursors`.
fn at(text: &str, cursors: &[usize]) -> Editor {
    let mut editor = editor(text);
    place(&mut editor, cursors);
    editor
}

fn cursors(editor: &Editor) -> Vec<usize> {
    let selections = editor.window().selections.iter();
    selections.map(|s| s.cursor).collect()
}

fn mark(editor: &Editor) -> Option<usize> {
    editor.window().selections.primary().mark
}

fn text(editor: &Editor) -> String {
    let rope = editor.current().1.text();
    rope.chunks_in_range(0..rope.len()).collect()
}

/// Runs `name` with `args` on `text` at `from`, and returns the text and the cursor after.
fn swapped(name: &str, text_before: &str, from: usize, args: Args) -> (String, usize) {
    let mut editor = at(text_before, &[from]);
    let (result, effects) = run(&mut editor, name, args);
    assert_eq!(result, Ok(()), "{name} on {text_before:?} at {from}");
    assert!(effects.redraw, "{name} on {text_before:?} at {from}");
    (text(&editor), cursor(&editor))
}

/// Runs `name` with `args` on `text` at `from`, which must fail with `error` and change
/// nothing.
fn refused(name: &str, text_before: &str, from: usize, args: Args, error: &str) {
    let mut editor = at(text_before, &[from]);
    let (result, effects) = run(&mut editor, name, args);
    assert_eq!(
        (result, effects),
        (Err(error.into()), Effects::default()),
        "{name} on {text_before:?} at {from}"
    );
    assert_eq!(text(&editor), text_before);
    assert_eq!(cursor(&editor), from);
}

const NOTHING: &str = "Don't have two things to transpose";

#[test]
fn transpose_chars_swaps_around_point_and_moves_on() {
    let chars = |text: &str, from: usize| swapped("transpose-chars", text, from, Args::NONE);
    assert_eq!(chars("abc", 1), ("bac".into(), 2));
    // At a line's end, the two before point, as Emacs's.
    assert_eq!(chars("ab\ncd", 2), ("ba\ncd".into(), 2));
    assert_eq!(chars("abc", 3), ("acb".into(), 3));
    // On an empty line, the line break before it and what is before that.
    assert_eq!(chars("a\n\nb", 2), ("\na\nb".into(), 2));
    refused(
        "transpose-chars",
        "ab",
        0,
        Args::NONE,
        "Beginning of buffer",
    );
    refused(
        "transpose-chars",
        "a\nb",
        1,
        Args::NONE,
        "Beginning of buffer",
    );
    // With an argument, the line's end is not looked at.
    refused(
        "transpose-chars",
        "ab",
        2,
        Args::numeric(1),
        "End of buffer",
    );
}

#[test]
fn transpose_chars_takes_display_clusters_whole() {
    let chars = |text: &str, from: usize| swapped("transpose-chars", text, from, Args::NONE);
    assert_eq!(chars("ae\u{301}", 4), ("e\u{301}a".into(), 4));
    assert_eq!(chars("👍🏽x", 8), ("x👍🏽".into(), 9));
    assert_eq!(chars("ab\r\ncd", 2), ("ba\r\ncd".into(), 2));
    assert_eq!(chars("か\u{3099}な", 6), ("なか\u{3099}".into(), 9));
}

#[test]
fn transpose_chars_drags_n_either_way() {
    let chars = |text: &str, from: usize, n: isize| {
        swapped("transpose-chars", text, from, Args::numeric(n))
    };
    assert_eq!(chars("abcd", 1, 2), ("bcad".into(), 3));
    assert_eq!(chars("abcd", 4, -1), ("abdc".into(), 3));
    assert_eq!(chars("abcd", 4, -2), ("adbc".into(), 2));
    refused(
        "transpose-chars",
        "abc",
        1,
        Args::numeric(5),
        "End of buffer",
    );
    refused(
        "transpose-chars",
        "ab",
        2,
        Args::numeric(-2),
        "Beginning of buffer",
    );
    refused(
        "transpose-chars",
        "ab",
        1,
        Args::numeric(isize::MIN),
        "Beginning of buffer",
    );
}

#[test]
fn transpose_chars_with_zero_swaps_after_point_and_mark() {
    let mut editor = at("abcd", &[0]);
    editor.current_mut().0.selections.push_primary_mark(2);
    let _ = run(&mut editor, "transpose-chars", Args::numeric(0));
    assert_eq!(text(&editor), "cbad");
    assert_eq!((cursor(&editor), mark(&editor)), (3, Some(1)));
    refused(
        "transpose-chars",
        "ab",
        0,
        Args::numeric(0),
        "No mark set in this buffer",
    );
    let mut editor = at("ab", &[2]);
    editor.current_mut().0.selections.push_primary_mark(0);
    assert_eq!(
        run(&mut editor, "transpose-chars", Args::numeric(0)).0,
        Err("End of buffer".into())
    );
    let mut editor = at("ab", &[0]);
    editor.current_mut().0.selections.push_primary_mark(0);
    assert_eq!(
        run(&mut editor, "transpose-chars", Args::numeric(0)).0,
        Err(NOTHING.into())
    );
}

#[test]
fn transpose_chars_at_every_cursor_and_the_first_error_after() {
    let mut editor = at("ab\ncd", &[1, 4]);
    let _ = run(&mut editor, "transpose-chars", Args::NONE);
    assert_eq!(
        (text(&editor), cursors(&editor)),
        ("ba\ndc".into(), vec![2, 5])
    );
    let mut editor = at("ab\ncd", &[0, 4]);
    let (result, effects) = run(&mut editor, "transpose-chars", Args::NONE);
    assert_eq!(result, Err("Beginning of buffer".into()));
    assert!(effects.redraw, "the second cursor swapped");
    assert_eq!(
        (text(&editor), cursors(&editor)),
        ("ab\ndc".into(), vec![0, 5])
    );
}

#[test]
fn transpose_words_drags_the_word_before_point_past_the_next() {
    let words = |text: &str, from: usize| swapped("transpose-words", text, from, Args::NONE);
    assert_eq!(words("foo bar", 3), ("bar foo".into(), 7));
    assert_eq!(words("foo bar", 1), ("bar foo".into(), 7), "inside a word");
    assert_eq!(words("foo bar", 0), ("bar foo".into(), 7), "at the start");
    assert_eq!(words("foo bar\nbaz", 7), ("foo baz\nbar".into(), 11));
    refused("transpose-words", "foo bar", 7, Args::NONE, NOTHING);
    refused("transpose-words", "foo", 1, Args::NONE, NOTHING);
    refused("transpose-words", "  ", 1, Args::NONE, NOTHING);
    refused("transpose-words", "", 0, Args::NONE, NOTHING);
}

#[test]
fn transpose_words_reads_japanese_words_as_word_motion_does() {
    let words = |text: &str, from: usize| swapped("transpose-words", text, from, Args::NONE);
    assert_eq!(words("日本語の文章で", 12), ("文章で日本語の".into(), 21));
    assert_eq!(words("ひらがな漢字", 12), ("漢字ひらがな".into(), 18));
}

#[test]
fn transpose_words_drags_n_either_way_and_with_zero_swaps_at_point_and_mark() {
    let words = |text: &str, from: usize, n: isize| {
        swapped("transpose-words", text, from, Args::numeric(n))
    };
    assert_eq!(words("a b c", 1, 2), ("b c a".into(), 5));
    assert_eq!(words("a b c", 5, -2), ("c a b".into(), 1));
    assert_eq!(words("foo bar baz", 11, -1), ("foo baz bar".into(), 7));
    refused("transpose-words", "a b", 1, Args::numeric(5), NOTHING);
    refused("transpose-words", "a b", 3, Args::numeric(-5), NOTHING);
    // The words around or after point and the mark.
    let mut editor = at("foo bar bazz", &[1]);
    editor.current_mut().0.selections.push_primary_mark(9);
    let _ = run(&mut editor, "transpose-words", Args::numeric(0));
    assert_eq!(text(&editor), "bazz bar foo");
    assert_eq!((cursor(&editor), mark(&editor)), (12, Some(4)));
    // Point before its word, the mark's word first.
    let mut editor = at("foo  bar", &[4]);
    editor.current_mut().0.selections.push_primary_mark(0);
    let _ = run(&mut editor, "transpose-words", Args::numeric(0));
    assert_eq!(text(&editor), "bar  foo");
    assert_eq!((cursor(&editor), mark(&editor)), (3, Some(8)));
    // Past the last word, point's thing is from the word before to the buffer's end, as
    // Emacs's step on and back finds it.
    let mut editor = at("foo bar  ", &[9]);
    editor.current_mut().0.selections.push_primary_mark(1);
    let _ = run(&mut editor, "transpose-words", Args::numeric(0));
    assert_eq!(text(&editor), "bar   foo");
    assert_eq!((cursor(&editor), mark(&editor)), (5, Some(9)));
    // Point before its word, outside what is swapped, still goes with it.
    let mut editor = at("  foo bar", &[0]);
    editor.current_mut().0.selections.push_primary_mark(7);
    let _ = run(&mut editor, "transpose-words", Args::numeric(0));
    assert_eq!(text(&editor), "  bar foo");
    assert_eq!((cursor(&editor), mark(&editor)), (9, Some(5)));
}

#[test]
fn transpose_words_at_every_cursor_and_each_text_swapped_once() {
    let mut editor = at("a b\nc dd", &[1, 5]);
    let _ = run(&mut editor, "transpose-words", Args::NONE);
    assert_eq!(
        (text(&editor), cursors(&editor)),
        ("b a\ndd c".into(), vec![3, 8])
    );
    // The second would swap `b`, which the first moved: it swaps nothing.
    let mut editor = at("a b c", &[1, 3]);
    assert_eq!(run(&mut editor, "transpose-words", Args::NONE).0, Ok(()));
    assert_eq!((text(&editor), cursors(&editor)), ("b a c".into(), vec![3]));
}

#[test]
fn transpose_words_past_the_budget_changes_nothing() {
    let words = "a ".repeat(3 << 20);
    refused(
        "transpose-words",
        &words,
        1,
        Args::numeric(3 << 20),
        "Count too large",
    );
}

#[test]
fn transpose_lines_swaps_with_the_line_above_and_moves_down() {
    let lines = |text: &str, from: usize| swapped("transpose-lines", text, from, Args::NONE);
    assert_eq!(lines("aaa\nbbb\nccc", 5), ("bbb\naaa\nccc".into(), 8));
    assert_eq!(lines("aaa\nbbb\nccc", 4), ("bbb\naaa\nccc".into(), 8));
    // On the first line, the first two.
    assert_eq!(lines("aaa\nbbb\n", 1), ("bbb\naaa\n".into(), 8));
    assert_eq!(lines("aaa\nbbb\n", 0), ("bbb\naaa\n".into(), 8));
    // A last line with no line break gets one, as Emacs's.
    assert_eq!(lines("aaa\nbbb", 5), ("bbb\naaa\n".into(), 8));
    // On the empty last line, a new empty line goes above the one before it.
    assert_eq!(lines("aaa\nbbb\n", 8), ("aaa\n\nbbb\n".into(), 9));
    assert_eq!(lines("abc", 1), ("\nabc\n".into(), 5));
    // Emacs's adds three here, from the character before the buffer's start.
    assert_eq!(lines("", 0), ("\n\n".into(), 2));
}

#[test]
fn transpose_lines_drags_n_either_way() {
    let lines = |text: &str, from: usize, n: isize| {
        swapped("transpose-lines", text, from, Args::numeric(n))
    };
    assert_eq!(lines("a\nb\nc\nd\n", 2, 2), ("b\nc\na\nd\n".into(), 6));
    // Past the end, as many line breaks as it takes.
    assert_eq!(lines("a\nb\n", 2, 3), ("b\n\n\na\n".into(), 6));
    assert_eq!(lines("a\nb\nc\n", 4, -1), ("b\na\nc\n".into(), 2));
    assert_eq!(lines("a\nb\nc\nd", 6, -2), ("c\na\nb\nd".into(), 2));
    refused(
        "transpose-lines",
        "a\nb\nc\n",
        4,
        Args::numeric(-2),
        NOTHING,
    );
    refused(
        "transpose-lines",
        "a\n",
        0,
        Args::numeric(isize::MAX),
        "Too much text to transpose",
    );
}

#[test]
fn transpose_lines_with_zero_swaps_the_lines_of_point_and_mark() {
    let mut editor = at("aa\nb\ncc\n", &[1]);
    editor.current_mut().0.selections.push_primary_mark(6);
    let _ = run(&mut editor, "transpose-lines", Args::numeric(0));
    assert_eq!(text(&editor), "cc\nb\naa\n");
    assert_eq!((cursor(&editor), mark(&editor)), (8, Some(3)));
    // A last line with no line break gets one here too.
    let mut editor = at("aa\nb", &[4]);
    editor.current_mut().0.selections.push_primary_mark(0);
    let _ = run(&mut editor, "transpose-lines", Args::numeric(0));
    assert_eq!(text(&editor), "b\naa\n");
    assert_eq!((cursor(&editor), mark(&editor)), (2, Some(5)));
    let mut editor = at("aa\nb", &[1]);
    editor.current_mut().0.selections.push_primary_mark(0);
    assert_eq!(
        run(&mut editor, "transpose-lines", Args::numeric(0)),
        (Err(NOTHING.into()), Effects::default())
    );
    assert_eq!(text(&editor), "aa\nb");
}

#[test]
fn transpose_lines_at_every_cursor_and_undone_at_once() {
    let mut editor = at("a\nb\nc\nd", &[2, 6]);
    let _ = run(&mut editor, "transpose-lines", Args::NONE);
    assert_eq!(
        (text(&editor), cursors(&editor)),
        ("b\na\nd\nc\n".into(), vec![4, 8])
    );
    let _ = run(&mut editor, "undo", Args::NONE);
    assert_eq!(text(&editor), "a\nb\nc\nd");
}

#[test]
fn the_transposes_are_changes_for_the_agent_channel() {
    let registry = registry();
    for name in ["transpose-chars", "transpose-words", "transpose-lines"] {
        let id = registry.lookup(name).unwrap();
        let reach = registry.iter().find(|(at, _)| *at == id).unwrap().1.reach;
        assert_eq!(reach, Reach::Change, "{name}");
    }
}
