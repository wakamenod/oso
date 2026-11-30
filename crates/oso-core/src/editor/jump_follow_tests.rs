//! Tests of how a jump follows what it looks at (ADR 0116, Q7): a change under its labels ends
//! it, a scroll finds its matches again while its string is read, and a window with no label in
//! it may change.
//!
//! Must not depend on: `command` or `keymap`; these run on the editor alone.

use super::Chose;
use super::jump_tests::{cells, cursor, editor, jump_for, line, targets};
use crate::buffer::{Mode, Replacement};
use crate::jump::{Kind, Stage};

#[test]
fn a_change_under_the_labels_ends_the_jump_saying_so_and_takes_the_next_key() {
    let mut editor = editor("a a\n");
    jump_for(&mut editor, "a");
    let id = editor.window().buffer();
    let edit = Replacement {
        range: 0..1,
        text: "b",
    };
    editor.apply_edits(id, &[edit]).unwrap();
    assert!(editor.follow_text());
    assert_eq!(line(&editor), "Jump ended: the text changed");
    // The person did not end it: the key meant for a label goes nowhere, and says why.
    let jump = editor.jump().unwrap();
    assert_eq!((jump.labelled(), jump.takes('a')), (0, false));
    let drawn = cells(&editor);
    assert!(
        drawn.labels.is_empty() && drawn.matches.is_empty(),
        "it draws nothing"
    );
    assert!(!editor.follow_text(), "nothing more to follow");
    editor.clear_echo();
    let before = cursor(&editor);
    assert_eq!(editor.jump_choose('a'), Ok(Chose::NoSuch));
    assert!(editor.jump().is_none());
    assert_eq!(cursor(&editor), before, "nothing moved");
    assert_eq!(line(&editor), "Jump ended: the text changed");
}

#[test]
fn a_scroll_finds_the_matches_again_while_reading_and_ends_the_labels() {
    let text = "a\n".repeat(100);
    let mut editor = editor(&text);
    let id = editor.tiled().0.id();
    assert!(editor.jump_begin(Kind::Char, false));
    editor.jump_add("a");
    assert_eq!(targets(&editor)[0], 0);
    assert!(editor.scroll_view(id, 20));
    assert!(editor.follow_text(), "found again");
    let top = editor.top_row() * 2;
    assert!(targets(&editor).iter().all(|&at| at >= top), "in view");
    assert!(!editor.follow_text(), "nothing moved since");

    editor.jump_show_labels();
    assert_eq!(editor.jump().unwrap().stage(), Stage::Labels);
    assert!(editor.scroll_view(id, -5));
    assert!(editor.follow_text());
    assert_eq!(line(&editor), "Jump ended: the view changed");
    assert_eq!(editor.jump_choose('a'), Ok(Chose::NoSuch));
    assert!(editor.jump().is_none());
}

#[test]
fn a_change_in_a_window_with_no_label_leaves_the_labels() {
    // A list beside the text, as `*Spaces*` with a session's spinner.
    let mut editor = editor("ab ab\n");
    let list = editor.add_internal_buffer("*list*", Mode::Fundamental);
    editor.set_internal_text(list, "one ⠦\n");
    editor.show_side_window(list, 12);
    jump_for(&mut editor, "ab");
    assert_eq!(editor.jump().unwrap().labelled(), 2);
    editor.set_internal_text(list, "one ⠧\n");
    assert!(!editor.follow_text(), "nothing under the labels changed");
    assert_eq!(line(&editor), "Jump: ab");
    assert!(!editor.follow_text(), "and nothing since");
    assert_eq!(editor.jump_choose('a'), Ok(Chose::Jumped));

    // A label in the list: its change ends the jump, as one under the text's does.
    editor.set_internal_text(list, "ab ⠦\n");
    jump_for(&mut editor, "ab");
    assert_eq!(editor.jump().unwrap().labelled(), 3);
    editor.set_internal_text(list, "ab ⠧\n");
    assert!(editor.follow_text());
    assert_eq!(line(&editor), "Jump ended: the text changed");
}
