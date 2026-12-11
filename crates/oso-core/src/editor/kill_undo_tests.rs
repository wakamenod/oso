//! Tests of undoing and redoing kills and pastes through [`Editor`], whose text goes back as
//! the rope's own chunks (ADR 0277).
//!
//! Must not depend on: `command` or `keymap`; the dispatcher's calls are written out here.

use std::collections::HashSet;

use proptest::prelude::*;

use super::edit_tests::{edit, editor_with, text};
use super::*;
use crate::display_map::tests::check_against;
use crate::rope::Rope;
use crate::rope::tests::{
    cases, check_against as rope_check_against, floor_boundary, text_strategy,
};

/// One step of a random session.
#[derive(Clone, Debug)]
enum Step {
    /// Kills the ranges between these offsets, as cursors would, in one command.
    Kill(Vec<usize>),
    /// Puts the text at the offset.
    Paste(usize, String),
    Undo,
    Redo,
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        3 => prop::collection::vec(0usize..1500, 2..7).prop_map(Step::Kill),
        2 => (0usize..1500, text_strategy(60)).prop_map(|(at, text)| Step::Paste(at, text)),
        3 => Just(Step::Undo),
        2 => Just(Step::Redo),
    ]
}

/// Where each chunk's text lives, to tell a shared chunk from a copy.
fn addresses(rope: &Rope) -> HashSet<*const u8> {
    rope.tree()
        .iter()
        .map(|chunk| chunk.as_str().as_ptr())
        .collect()
}

/// Runs `edits` as one command.
fn command(editor: &mut Editor, id: BufferId, edits: &[Replacement<'_>]) {
    editor.begin_undo_group();
    editor.apply_edits(id, edits).unwrap();
    editor.end_undo_group();
}

/// Checks the buffer's rope and display against `expected`.
fn check(editor: &Editor, id: BufferId, expected: &str) {
    let buffer = editor.buffer(id).unwrap();
    rope_check_against(buffer.text(), expected);
    check_against(&buffer.display(), expected, buffer.tab_width());
}

#[test]
fn undoing_a_kill_shares_the_chunks_it_killed() {
    let original = "日本語 text\r\n👨\u{200d}👩\u{200d}👧 e\u{301}\t🇯🇵".repeat(200);
    let (mut editor, id) = editor_with(&original);
    let before = addresses(editor.buffer(id).unwrap().text());
    let range = floor_boundary(&original, 100)..floor_boundary(&original, original.len() - 100);
    command(&mut editor, id, &[edit(range, "")]);
    editor.undo().unwrap();
    check(&editor, id, &original);
    let after = addresses(editor.buffer(id).unwrap().text());
    // All but the chunks at the kill's two ends and the two it was cut from.
    assert!(before.len() > 100);
    assert!(before.intersection(&after).count() + 4 >= before.len());
    editor.redo().unwrap();
    editor.undo().unwrap();
    assert_eq!(text(&editor, id), original);
}

proptest! {
    #![proptest_config(ProptestConfig { cases: cases(), ..ProptestConfig::default() })]

    /// Kills at several cursors, pastes, undos and redos give the text a model of the history
    /// gives, built from scratch each time, with the rope's invariants and a display that
    /// matches it.
    #[test]
    fn kills_undone_and_redone_match_a_model(
        start in text_strategy(200),
        steps in prop::collection::vec(step(), 1..24),
    ) {
        let (mut editor, id) = editor_with(&start);
        // The states the history can return to, and the one the buffer is in.
        let mut states = vec![start];
        let mut now = 0;
        for step in steps {
            let current = states[now].clone();
            match step {
                Step::Kill(offsets) => {
                    let mut offsets: Vec<usize> =
                        offsets.into_iter().map(|at| floor_boundary(&current, at)).collect();
                    offsets.sort_unstable();
                    offsets.dedup();
                    let ranges: Vec<_> = offsets
                        .chunks_exact(2)
                        .map(|pair| pair[0]..pair[1])
                        .collect();
                    if ranges.is_empty() {
                        continue;
                    }
                    let edits: Vec<_> = ranges.iter().map(|range| edit(range.clone(), "")).collect();
                    command(&mut editor, id, &edits);
                    let mut next = current;
                    for range in ranges.iter().rev() {
                        next.replace_range(range.clone(), "");
                    }
                    states.truncate(now + 1);
                    states.push(next);
                    now += 1;
                }
                Step::Paste(at, pasted) => {
                    if pasted.is_empty() {
                        continue;
                    }
                    let at = floor_boundary(&current, at);
                    command(&mut editor, id, &[edit(at..at, &pasted)]);
                    let mut next = current;
                    next.insert_str(at, &pasted);
                    states.truncate(now + 1);
                    states.push(next);
                    now += 1;
                }
                Step::Undo => {
                    prop_assert_eq!(editor.undo().is_ok(), now > 0);
                    now = now.saturating_sub(1);
                }
                Step::Redo => {
                    prop_assert_eq!(editor.redo().is_ok(), now + 1 < states.len());
                    now = (now + 1).min(states.len() - 1);
                }
            }
            check(&editor, id, &states[now]);
        }
        // All the way back and forward again.
        while editor.undo().is_ok() {}
        check(&editor, id, &states[0]);
        while editor.redo().is_ok() {}
        check(&editor, id, states.last().unwrap());
    }
}
