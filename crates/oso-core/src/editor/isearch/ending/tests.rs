//! Tests of what a search leaves when a prompt, another buffer or a kill ends it (ADR 0082): its
//! string in the history of its kind, where it began on the mark ring, and nothing of it around
//! a buffer that may hold secrets.
//!
//! Must not depend on: `command` or `keymap`; these run on the editor alone.

use crate::buffer::Buffer;
use crate::editor::test_buffers::secret_buffer;
use crate::editor::{Editor, Quit};

/// An editor whose searches are literal, short enough for a key to find each match itself.
fn editor(text: &str) -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_text("notes.txt", text));
    editor.set_migemo(false);
    editor
}

fn search(editor: &mut Editor, text: &str) {
    editor.isearch_begin(false, false);
    editor.isearch_add(text);
}

/// The strings `C-s M-p` goes back through, the newest first.
fn history(editor: &Editor, regexp: bool) -> Vec<&str> {
    let name = if regexp { "isearch-regexp" } else { "isearch" };
    (0..)
        .map_while(|index| editor.histories.get(name, index))
        .collect()
}

#[test]
fn a_prompt_over_a_search_keeps_its_string_and_where_it_began() {
    let mut editor = editor("abc abc");
    let kind = crate::minibuffer::Kind::Number { history: None };
    editor.isearch_begin(false, true);
    editor.isearch_add("b.");
    editor.open_prompt("Go to line: ", kind).unwrap();
    assert_eq!(history(&editor, true), ["b."]);
    assert!(history(&editor, false).is_empty());
    editor.quit();
    let primary = *editor.window().selections.primary();
    assert_eq!((primary.cursor, primary.mark), (3, Some(0)));
    // With no string there is nothing to keep.
    editor.isearch_begin(false, false);
    editor.open_prompt("Go to line: ", kind).unwrap();
    assert!(history(&editor, false).is_empty());
}

#[test]
fn showing_another_buffer_or_a_kill_keeps_the_string_and_c_g_does_not() {
    let mut editor = editor("one two three");
    let first = editor.window().buffer();
    let other = editor.add_buffer(Buffer::from_text("other", "plain"));
    search(&mut editor, "one");
    editor.show(other);
    assert_eq!(history(&editor, false), ["one"]);
    assert_eq!(editor.window().selections.primary().mark, None);
    editor.show(first);
    assert_eq!(editor.window().selections.primary().mark, Some(0));
    search(&mut editor, "two");
    editor.kill_buffer(first);
    assert!(editor.isearch().is_none());
    assert_eq!(history(&editor, false), ["two", "one"]);
    search(&mut editor, "plain");
    assert_eq!(editor.quit(), Quit::Search);
    assert_eq!(history(&editor, false), ["two", "one"]);
}

#[test]
fn a_window_gone_from_the_search_s_buffer_keeps_the_string_and_gets_no_mark() {
    let mut editor = editor("one two");
    let other = editor.add_buffer(Buffer::from_text("other", "plain"));
    search(&mut editor, "two");
    let _ = editor.windows[0].show(other);
    assert!(editor.follow_text());
    assert!(editor.isearch().is_none());
    assert_eq!(history(&editor, false), ["two"]);
    assert_eq!(editor.window().selections.primary().mark, None);
}

#[test]
fn a_search_around_a_secret_that_a_prompt_or_a_buffer_ends_keeps_nothing() {
    let mut buffer = secret_buffer();
    buffer.apply_load(crate::load::decode_all(b"TOKEN=abc", Default::default()));
    let mut editor = Editor::with_buffer(buffer);
    let other = editor.add_buffer(Buffer::from_text("other", "plain"));
    search(&mut editor, "abc");
    let kind = crate::minibuffer::Kind::Number { history: None };
    editor.open_prompt("Go to line: ", kind).unwrap();
    editor.quit();
    assert!(history(&editor, false).is_empty());
    search(&mut editor, "abc");
    editor.show(other);
    assert!(editor.isearch().is_none());
    assert!(history(&editor, false).is_empty());
}
