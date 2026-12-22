//! Tests of `M-%` in isearch on the editor (ADR 0082): where the cursor goes, the histories, the
//! search's case, a region as the scope, what is refused, and a secret.
//!
//! Must not depend on: `command` or `keymap`; these run on the editor alone.

use crate::buffer::Buffer;
use crate::editor::edit_tests::self_insert;
use crate::editor::test_buffers::secret_buffer;
use crate::editor::{Editor, ReplaceAnswer, ReplaceError};
use crate::selection::{MarkActive, Selection, SelectionSet};

const HISTORY: &str = "query-replace";

fn editor(text: &str) -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_text("notes.txt", text));
    editor.set_migemo(false);
    editor
}

fn search(editor: &mut Editor, backward: bool, text: &str) {
    editor.isearch_begin(backward, false);
    editor.isearch_add(text);
}

/// `M-%`, or `C-M-%` if `regexp`, whose prompt then opens.
fn ask(editor: &mut Editor, regexp: bool) {
    let opened = editor.isearch_query_replace(regexp, "with: ".to_owned(), HISTORY);
    assert!(opened.unwrap().is_some());
    assert!(editor.isearch().is_none());
}

/// Answers the prompt with `to`, begins, and replaces every match.
fn replace_all(editor: &mut Editor, to: &str) -> String {
    self_insert(editor, to);
    editor.submit_prompt().unwrap();
    editor.replace_begin_searched(to).unwrap();
    editor.replace_answer(ReplaceAnswer::All);
    while editor.replace_works() {
        editor.replace_continue();
    }
    editor.current().1.text().to_string()
}

fn entries(editor: &Editor, name: &str) -> Vec<String> {
    editor.histories.entries(name).map(str::to_owned).collect()
}

fn cursor(editor: &Editor) -> usize {
    editor.window().selections.primary().cursor
}

#[test]
fn it_begins_at_the_match_and_keeps_the_string_in_both_histories() {
    let mut editor = editor("foo a foo b foo");
    search(&mut editor, false, "foo");
    editor.isearch_repeat(false);
    assert_eq!(cursor(&editor), 9);
    ask(&mut editor, false);
    assert_eq!(entries(&editor, "isearch"), ["foo"]);
    assert_eq!(entries(&editor, HISTORY), ["foo"]);
    assert_eq!(replace_all(&mut editor, "x"), "foo a x b x");
    assert_eq!(editor.last_replace(false), Some(("foo", "x")));
}

#[test]
fn a_backward_search_is_at_its_match_s_start_already() {
    let mut editor = editor("foo a foo b");
    editor.window_mut(0).0.selections = SelectionSet::new(11);
    search(&mut editor, true, "foo");
    assert_eq!(cursor(&editor), 6);
    ask(&mut editor, false);
    assert_eq!(replace_all(&mut editor, "x"), "foo a x b");
}

#[test]
fn the_case_is_the_search_s() {
    let mut editor = editor("Foo foo FOO");
    search(&mut editor, false, "foo");
    ask(&mut editor, false);
    assert_eq!(replace_all(&mut editor, "bar"), "Bar bar BAR");
    let mut editor = self::editor("Foo foo FOO");
    search(&mut editor, false, "foo");
    editor.isearch_toggle_case();
    ask(&mut editor, false);
    assert_eq!(replace_all(&mut editor, "bar"), "Foo bar FOO");
    // So a regexp's, taken from a literal search.
    let mut editor = self::editor("Foo foo FOO");
    search(&mut editor, false, "fo+");
    editor.isearch_toggle_case();
    ask(&mut editor, true);
    assert_eq!(entries(&editor, "isearch-regexp"), ["fo+"]);
    assert!(entries(&editor, "isearch").is_empty());
    assert_eq!(replace_all(&mut editor, "bar"), "Foo bar FOO");
}

#[test]
fn a_region_shown_is_the_scope_and_holds_the_match() {
    let mut editor = editor("foo foo foo foo");
    editor.window_mut(0).0.selections =
        SelectionSet::from_parts(vec![Selection::at(4)], 0).unwrap();
    let selections = &mut editor.window_mut(0).0.selections;
    selections.push_marks();
    selections.set_mark_active(MarkActive::Active);
    search(&mut editor, false, "foo");
    editor.isearch_repeat(false);
    assert_eq!(cursor(&editor), 11);
    ask(&mut editor, false);
    assert_eq!(replace_all(&mut editor, "x"), "foo x x foo");
}

#[test]
fn a_regexp_that_does_not_compile_leaves_the_search_on() {
    let mut editor = editor("f(oo");
    search(&mut editor, false, "f(");
    let refused = editor.isearch_query_replace(true, String::new(), HISTORY);
    assert!(matches!(refused, Err(ReplaceError::Regexp(_))));
    assert!(!editor.isearch().unwrap().regexp());
    assert!(editor.prompt().is_none());
    assert_eq!(
        editor.replace_begin_searched("x"),
        Err(ReplaceError::EmptyString)
    );
}

#[test]
fn around_a_secret_no_history_keeps_the_string() {
    let mut editor = editor("foo foo");
    let first = editor.window().buffer();
    // A secret shown while the search went on, and gone since.
    search(&mut editor, false, "foo");
    editor.isearch.as_mut().unwrap().note_secret();
    ask(&mut editor, false);
    assert!(editor.prompt().unwrap().around_secret());
    assert!(entries(&editor, "isearch").is_empty());
    assert!(entries(&editor, HISTORY).is_empty());
    self_insert(&mut editor, "x");
    editor.submit_prompt().unwrap();
    editor.replace_begin_searched("x").unwrap();
    assert!(editor.replace().unwrap().around_secret());
    assert_eq!(editor.last_replace(false), None);
    assert!(entries(&editor, HISTORY).is_empty());
    assert_eq!(editor.window().buffer(), first);
    let mut buffer = secret_buffer();
    buffer.apply_load(crate::load::decode_all(b"TOKEN=abc", Default::default()));
    let mut editor = Editor::with_buffer(buffer);
    search(&mut editor, false, "abc");
    ask(&mut editor, false);
    assert!(entries(&editor, "isearch").is_empty());
    assert!(entries(&editor, HISTORY).is_empty());
}
