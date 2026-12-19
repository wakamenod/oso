//! Scenario tests of the keys that add cursors, through the [`Dispatcher`] (ADR 0037,
//! ADR 0091).
//!
//! Must not depend on: `app`, winit, the renderer or the GPU; these run on every
//! OS with no window.

use oso_core::editor::Editor;

use super::motion_tests::{at, cursors, drain, send, text};
use crate::commands::kept_messages;

fn last_message(editor: &Editor) -> Option<String> {
    kept_messages(editor).pop()
}

#[test]
fn c_greater_marks_the_next_ones_and_typing_replaces_them_all() {
    let (mut d, mut editor) = at("foo bar foo foo", &[1]);
    assert!(send(&mut d, &mut editor, "C-> C->").redraw);
    assert_eq!(cursors(&editor), [3, 11, 15]);
    send(&mut d, &mut editor, "x");
    assert_eq!(text(&editor), "x bar x x");
    assert_eq!(cursors(&editor), [1, 7, 9]);
}

#[test]
fn c_g_hides_the_regions_and_then_leaves_one_cursor() {
    let (mut d, mut editor) = at("ab ab ab", &[0]);
    send(&mut d, &mut editor, "C-> C->");
    send(&mut d, &mut editor, "C-g");
    assert_eq!(cursors(&editor), [2, 5, 8]);
    assert!(!editor.window().selections.mark_active().is_active());
    send(&mut d, &mut editor, "C-a C-g");
    assert_eq!(cursors(&editor), [0]);
}

#[test]
fn a_negative_count_removes_and_a_skip_moves_on() {
    let (mut d, mut editor) = at("ab ab ab ab", &[0]);
    send(&mut d, &mut editor, "C-> C->");
    send(&mut d, &mut editor, "C-u - C->");
    assert_eq!(cursors(&editor), [2, 5]);
    send(&mut d, &mut editor, "C-M->");
    assert_eq!(cursors(&editor), [2, 8]);
    send(&mut d, &mut editor, "C-<");
    assert_eq!(cursors(&editor), [2, 8], "nothing before the first");
    assert_eq!(last_message(&editor).as_deref(), Some("No more matches"));
}

#[test]
fn c_c_c_less_puts_one_on_every_occurrence() {
    let (mut d, mut editor) = at("ab ab abc ab", &[4]);
    send(&mut d, &mut editor, "C-c C-<");
    assert_eq!(cursors(&editor), [2, 5, 12]);
}

#[test]
fn c_x_spc_puts_one_on_each_line() {
    let (mut d, mut editor) = at("one\ntwo\nthree\n", &[1]);
    send(&mut d, &mut editor, "C-SPC C-n C-n C-x SPC");
    assert_eq!(cursors(&editor), [1, 5, 9]);
    send(&mut d, &mut editor, "-");
    assert_eq!(text(&editor), "o-ne\nt-wo\nt-hree\n");
}

#[test]
fn every_c_g_drops_a_search_for_cursors_also_under_a_prefix() {
    let far = format!("needle {}needle", "-".repeat(600 * 1024));
    let (mut d, mut editor) = at(&far, &[0]);
    send(&mut d, &mut editor, "C->");
    send(&mut d, &mut editor, "C-x C-g");
    assert!(editor.take_isearch_job().is_none(), "the job was dropped");
    send(&mut d, &mut editor, "C-> C-g");
    assert!(editor.take_isearch_job().is_none());
}

#[test]
fn c_greater_in_a_search_marks_the_match_and_the_next() {
    let (mut d, mut editor) = at("ab AB ab", &[0]);
    send(&mut d, &mut editor, "C-s a b");
    drain(&mut editor);
    send(&mut d, &mut editor, "C->");
    // `C->` searches for the next match itself.
    drain(&mut editor);
    assert!(editor.isearch().is_none());
    assert_eq!(cursors(&editor), [2, 5]);
}

#[test]
fn c_c_c_less_in_a_search_marks_every_match() {
    let (mut d, mut editor) = at("ab x ab x ab", &[0]);
    send(&mut d, &mut editor, "C-s a b");
    // The match, which the key finds itself when it has the time, and not yet the count,
    // which comes after it.
    let mut held = Vec::new();
    if let Some(job) = editor.take_isearch_job() {
        job.run(|report| held.push(report));
    }
    let mut held = held.into_iter();
    while cursors(&editor) != [2] {
        editor.isearch_reported(held.next().expect("a report finds the match"));
    }
    assert_eq!(editor.isearch().and_then(|search| search.count()), None);
    send(&mut d, &mut editor, "C-c C-<");
    assert!(editor.isearch().is_some(), "it waits for the count");
    assert_eq!(
        last_message(&editor).as_deref(),
        Some("Still counting matches")
    );
    for report in held {
        editor.isearch_reported(report);
    }
    drain(&mut editor);
    send(&mut d, &mut editor, "C-c C-<");
    // It finds every match itself.
    drain(&mut editor);
    assert!(editor.isearch().is_none());
    assert_eq!(cursors(&editor), [2, 7, 12]);
}

#[test]
fn another_key_under_c_c_ends_the_search_and_runs_as_it_would() {
    let (mut d, mut editor) = at("ab ab", &[0]);
    send(&mut d, &mut editor, "C-s a b C-c C-g");
    assert!(
        editor.isearch().is_some(),
        "C-g under C-c cancels the prefix alone"
    );
    send(&mut d, &mut editor, "C-c x");
    assert!(editor.isearch().is_none());
    assert_eq!(text(&editor), "ab ab", "C-c x is bound to nothing");
}

#[test]
fn a_sequence_under_c_c_that_isearch_does_not_bind_runs_its_own_command() {
    let registry = crate::commands::registry();
    let table = [("C-s", "isearch-forward"), ("C-c C-e", "move-end-of-line")];
    let global = oso_core::keymap::Keymap::from_table(&registry, &table).unwrap();
    let mut d = super::Dispatcher::with(registry, global);
    let (_, mut editor) = at("ab ab x", &[0]);
    send(&mut d, &mut editor, "C-s a b C-c C-e");
    assert!(editor.isearch().is_none());
    assert_eq!(
        cursors(&editor),
        [7],
        "the search ended at 2, then C-c C-e ran"
    );
}

#[test]
fn the_longest_word_a_query_holds_is_found_whole_both_ways() {
    // A word of the most characters a query holds, each of four bytes, as the display map
    // reads them outside oso-core's tests: its checks fit their caps (ADR 0101).
    let word = "\u{20000}".repeat(1024);
    let start = |index: usize| index * (word.len() + 1);
    let all = format!("{word} {word} {word}");
    let (mut d, mut editor) = at(&all, &[0]);
    send(&mut d, &mut editor, "C->");
    assert_eq!(cursors(&editor), [start(1) - 1, start(2) - 1]);
    let (mut d, mut editor) = at(&all, &[all.len()]);
    send(&mut d, &mut editor, "C-<");
    assert_eq!(cursors(&editor), [start(2) - 1, all.len()]);
}
