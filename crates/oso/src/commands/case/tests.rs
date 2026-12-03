//! Tests of the case commands: Unicode's maps, Japanese text, words as `forward-word` finds
//! them, N and a negative N, several cursors, marks, one undo step and the limits (ADR 0214).
//!
//! Must not depend on: winit, the GPU or `bindings`.

use oso_core::command::{Args, Effects};
use oso_core::editor::Editor;
use oso_core::selection::{Selection, SelectionSet};

use super::{TOO_MUCH_TEXT, merged, titlecase};
use crate::commands::tests::{editor, run};

/// An editor on `text` with a selection for each of `selections`, a cursor and a mark, the
/// first the primary.
fn at(text: &str, selections: &[(usize, Option<usize>)]) -> Editor {
    let mut editor = editor(text);
    let selections = (selections.iter())
        .map(|&(cursor, mark)| Selection {
            mark,
            ..Selection::at(cursor)
        })
        .collect();
    editor.current_mut().0.selections = SelectionSet::from_parts(selections, 0).unwrap();
    editor
}

fn text(editor: &Editor) -> String {
    let rope = editor.current().1.text();
    rope.chunks_in_range(0..rope.len()).collect()
}

fn places(editor: &Editor) -> Vec<(usize, Option<usize>)> {
    let selections = editor.window().selections.iter();
    selections.map(|s| (s.cursor, s.mark)).collect()
}

/// Runs `name` with `args` on `before` at `from`, and returns the text and the cursor after.
fn cased(name: &str, before: &str, from: usize, args: Args) -> (String, usize) {
    let mut editor = at(before, &[(from, None)]);
    let (result, _) = run(&mut editor, name, args);
    assert_eq!(result, Ok(()), "{name} on {before:?} at {from}");
    (text(&editor), places(&editor)[0].0)
}

fn up(before: &str, from: usize) -> (String, usize) {
    cased("upcase-word", before, from, Args::NONE)
}

fn down(before: &str, from: usize) -> (String, usize) {
    cased("downcase-word", before, from, Args::NONE)
}

fn capital(before: &str, from: usize) -> (String, usize) {
    cased("capitalize-word", before, from, Args::NONE)
}

fn s(text: &str, at: usize) -> (String, usize) {
    (text.to_owned(), at)
}

#[test]
fn a_word_changes_from_point_and_point_goes_past_it() {
    assert_eq!(up("hello world", 0), s("HELLO world", 5));
    assert_eq!(down("HELLO World", 5), s("HELLO world", 11));
    assert_eq!(capital("hello world", 0), s("Hello world", 5));
    assert_eq!(capital("HELLO world", 0), s("Hello world", 5));
    // From inside a word, the character at point is the one titled, as Emacs's.
    assert_eq!(capital("hello", 2), s("heLlo", 5));
    assert_eq!(up("hello", 2), s("heLLO", 5));
    // Past what is not a word, which has no case, to the end of the next.
    assert_eq!(up("  (abc) x", 0), s("  (ABC) x", 6));
    // At the end of the buffer, nothing, and no signal.
    assert_eq!(up("abc", 3), s("abc", 3));
}

#[test]
fn words_are_forward_word_s_so_camel_case_is_two() {
    assert_eq!(up("fooBar", 0), s("FOOBar", 3));
    assert_eq!(capital("fooBAR", 0), s("FooBAR", 3));
    let two = cased("capitalize-word", "fooBAR", 0, Args::numeric(2));
    assert_eq!(two, s("FooBar", 6));
    let two = cased("upcase-word", "one two three", 0, Args::numeric(2));
    assert_eq!(two, s("ONE TWO three", 7));
}

#[test]
fn a_negative_count_changes_the_words_before_point_and_leaves_point() {
    let back = |name, before: &str, from, n| cased(name, before, from, Args::numeric(n));
    assert_eq!(back("upcase-word", "one two", 7, -1), s("one TWO", 7));
    assert_eq!(back("upcase-word", "one two ", 8, -2), s("ONE TWO ", 8));
    assert_eq!(back("capitalize-word", "one two", 7, -2), s("One Two", 7));
    // Point stays after the text before it, which may grow.
    assert_eq!(back("upcase-word", "straße", 7, -1), s("STRASSE", 7));
    assert_eq!(back("upcase-word", "x straße", 9, -1), s("x STRASSE", 9));
    assert_eq!(back("downcase-word", "ONE", 0, -1), s("ONE", 0));
}

#[test]
fn case_follows_unicode_with_its_longer_maps() {
    // `ß` has no capital of one character in Unicode's maps; point goes past the new text.
    assert_eq!(up("straße x", 0), s("STRASSE x", 7));
    assert_eq!(capital("ßa", 0), s("Ssa", 3));
    assert_eq!(up("ﬁne", 0), s("FINE", 4));
    // `İ` lowers to `i` with a combining dot, a character longer.
    assert_eq!(down("İ", 0), s("i\u{307}", 3));
    // Digraphs and Georgian have a title case of their own.
    assert_eq!(capital("ǆungla", 0), s("ǅungla", 7));
    assert_eq!(up("ǆ", 0), s("Ǆ", 2));
    assert_eq!(capital("ანა", 0), s("ანა", 9));
    assert_eq!(up("ა", 0).0, "Ა");
    // Full-width letters have case; accents stay on their letters.
    assert_eq!(up("ａｂｃ", 0), s("ＡＢＣ", 9));
    assert_eq!(up("e\u{301}te\u{301}", 0), s("E\u{301}TE\u{301}", 7));
}

#[test]
fn a_capital_sigma_ends_a_word_as_a_final_sigma() {
    let two = cased("downcase-word", "ΟΔΟΣ ΣΑ", 0, Args::numeric(2));
    assert_eq!(two.0, "οδος σα");
    assert_eq!(down("ΣΑΣ'", 0).0, "σας'");
    // Alone it has no letter before it, so it is no final sigma.
    assert_eq!(down("Σ", 0).0, "σ");
    // What follows the word counts: a letter after the range is still a letter.
    let mut editor = at("ΑΣΑ", &[(0, Some(4))]);
    run(&mut editor, "downcase-region", Args::NONE).0.unwrap();
    assert_eq!(text(&editor), "ασΑ");
}

#[test]
fn text_with_no_case_is_no_edit_but_point_moves() {
    let mut editor = at("日本語 abc", &[(0, None)]);
    let (result, effects) = run(&mut editor, "upcase-word", Args::NONE);
    assert_eq!(result, Ok(()));
    assert_eq!(text(&editor), "日本語 abc");
    assert_eq!(places(&editor), [(9, None)]);
    assert!(effects.redraw);
    assert!(!editor.current().1.is_modified());
    assert_eq!(
        run(&mut editor, "undo", Args::NONE).0,
        Err("No further undo information".to_owned())
    );
    // Upper case already: no edit either.
    let mut editor = at("ABC", &[(0, None)]);
    run(&mut editor, "upcase-word", Args::NONE).0.unwrap();
    assert!(!editor.current().1.is_modified());
    // Kana and kanji are words of their own as `M-f` finds them, and mixed text changes only
    // its letters.
    assert_eq!(up("漢字かなabc", 0), s("漢字かなabc", 12));
    assert_eq!(up("abc漢字", 0), s("ABC漢字", 3));
}

#[test]
fn every_cursor_changes_its_word_as_one_undo_step() {
    let mut editor = at("aa bb cc", &[(0, None), (3, None)]);
    let (result, effects) = run(&mut editor, "upcase-word", Args::NONE);
    assert_eq!(result, Ok(()));
    assert!(effects.redraw);
    assert_eq!(text(&editor), "AA BB cc");
    assert_eq!(places(&editor), [(2, None), (5, None)]);
    run(&mut editor, "undo", Args::NONE).0.unwrap();
    assert_eq!(text(&editor), "aa bb cc");
    // Cursors whose words overlap change them once, and meet past them.
    let mut editor = at("abc def", &[(0, None), (1, None)]);
    run(&mut editor, "capitalize-word", Args::NONE).0.unwrap();
    assert_eq!(text(&editor), "Abc def");
    assert_eq!(places(&editor), [(3, None)]);
    // Each cursor lands past its own new text, which grows before the others.
    let mut editor = at("ßa ßb", &[(0, None), (4, None)]);
    run(&mut editor, "upcase-word", Args::NONE).0.unwrap();
    assert_eq!(text(&editor), "SSA SSB");
    assert_eq!(places(&editor), [(3, None), (7, None)]);
}

#[test]
fn a_mark_in_the_text_keeps_its_place() {
    // The mark after `İ`, which lowers a byte longer, stays after what it became.
    let mut editor = at("AİBC", &[(0, Some(3))]);
    run(&mut editor, "downcase-word", Args::NONE).0.unwrap();
    assert_eq!(text(&editor), "ai\u{307}bc");
    assert_eq!(places(&editor), [(6, Some(4))]);
    // And the one before it, before.
    let mut editor = at("AİBC", &[(0, Some(1))]);
    run(&mut editor, "downcase-word", Args::NONE).0.unwrap();
    assert_eq!(places(&editor), [(6, Some(1))]);
}

#[test]
fn a_region_changes_and_point_and_mark_stay_in_place() {
    let region = |name, before: &str, cursor, mark| {
        let mut editor = at(before, &[(cursor, Some(mark))]);
        let (result, _) = run(&mut editor, name, Args::NONE);
        assert_eq!(result, Ok(()), "{name} on {before:?}");
        (text(&editor), places(&editor))
    };
    let after = |text: &str, cursor, mark| (text.to_owned(), vec![(cursor, Some(mark))]);
    assert_eq!(
        region("upcase-region", "abc def", 3, 0),
        after("ABC def", 3, 0)
    );
    assert_eq!(
        region("upcase-region", "abc def", 0, 3),
        after("ABC def", 0, 3)
    );
    assert_eq!(
        region("downcase-region", "ABC DEF", 5, 1),
        after("Abc dEF", 5, 1)
    );
    // `ﬁ` takes three bytes and `FI` two: point stays after the text, before `!`.
    assert_eq!(region("upcase-region", "ﬁx!", 4, 0), after("FIX!", 3, 0));
    assert_eq!(
        region("capitalize-region", "hello WORLD fooBar", 18, 0),
        after("Hello World FooBar", 18, 0)
    );
    // From inside a word, as Emacs's: the region's start is titled.
    assert_eq!(
        region("capitalize-region", "hello", 5, 2),
        after("heLlo", 5, 2)
    );
}

#[test]
fn a_region_needs_a_mark_at_every_cursor() {
    let mut editor = at("abc", &[(0, Some(3)), (1, None)]);
    let (result, effects) = run(&mut editor, "upcase-region", Args::NONE);
    assert_eq!(
        (result, effects),
        (
            Err("No mark set in this buffer".to_owned()),
            Effects::default()
        )
    );
    assert_eq!(text(&editor), "abc");
}

#[test]
fn every_region_changes_as_one_undo_step() {
    let mut editor = at("ab cd ef", &[(2, Some(0)), (8, Some(6))]);
    run(&mut editor, "upcase-region", Args::NONE).0.unwrap();
    assert_eq!(text(&editor), "AB cd EF");
    run(&mut editor, "undo", Args::NONE).0.unwrap();
    assert_eq!(text(&editor), "ab cd ef");
}

#[test]
fn a_read_only_buffer_refuses_them_even_with_nothing_to_change() {
    for name in ["upcase-word", "downcase-word", "capitalize-word"] {
        let mut editor = Editor::default();
        let page = editor.add_page_buffer("*web: example.com*");
        editor.show(page);
        let (result, effects) = run(&mut editor, name, Args::NONE);
        assert_eq!(
            (result, effects),
            (Err("Buffer is read-only".to_owned()), Effects::default()),
            "{name}"
        );
    }
}

#[test]
fn a_region_past_what_one_command_inserts_changes_nothing() {
    let big = "a".repeat(super::MAX_INSERT + 1);
    let mut editor = at(&big, &[(big.len(), Some(0))]);
    let (result, _) = run(&mut editor, "upcase-region", Args::NONE);
    assert_eq!(result, Err(TOO_MUCH_TEXT.to_owned()));
    assert!(!editor.current().1.is_modified());
}

#[test]
fn overlapping_ranges_join_and_touching_ones_stay_apart() {
    assert_eq!(merged([3..5, 0..4, 5..6, 7..7].into_iter()), [0..5, 5..6]);
}

#[test]
fn titlecase_differs_from_upper_case_only_where_unicode_says() {
    let title = |c| {
        let mut out = String::new();
        titlecase(c, &mut out);
        out
    };
    assert_eq!(title('a'), "A");
    assert_eq!(title('ß'), "Ss");
    assert_eq!(title('ǉ'), "ǈ");
    assert_eq!(title('ﬃ'), "Ffi");
    assert_eq!(title('ᾳ'), "ᾼ");
    assert_eq!(title('ᾀ'), "ᾈ");
    assert_eq!(title('ᾈ'), "ᾈ");
    assert_eq!(title('ა'), "ა");
    assert_eq!(title('ŉ'), "ʼN");
    assert_eq!(title('1'), "1");
    // The table is sorted, for its search.
    assert!(super::TITLES.windows(2).all(|pair| pair[0].0 < pair[1].0));
}
