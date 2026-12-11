//! Tests of applying an undo group a slice at a time (ADR 0119): a splice's text put back in
//! pieces, and what the slices count.
//!
//! Must not depend on: `window`, `editor` or `command`; these see only text.

use super::super::splice::tests::{apply_in_slices, plain};
use super::*;
use crate::display_map::TabWidth;
use crate::display_map::tests::check_against;
use crate::rope::tests::{
    cases, check_against as rope_check_against, floor_boundary, text_strategy,
};
use proptest::prelude::*;

#[test]
fn ranges_added_join_those_they_meet() {
    let mut ranges = Vec::new();
    add_descending(&mut ranges, 20..30);
    add_descending(&mut ranges, 5..8);
    assert_eq!(ranges, [20..30, 5..8]);
    // Out of order, between them, and touching the one below.
    add_descending(&mut ranges, 8..12);
    assert_eq!(ranges, [20..30, 5..12]);
    add_descending(&mut ranges, 40..41);
    assert_eq!(ranges, [40..41, 20..30, 5..12]);
    add_descending(&mut ranges, 0..50);
    assert_eq!(ranges.first(), Some(&(0..50)));
    assert_eq!(ranges.len(), 1);
}

#[test]
fn a_kill_goes_back_in_pieces_and_undoes_as_one_splice() {
    let killed = "日本語 text\r\n".repeat(40);
    let text = "before|after";
    let group: Vec<Batch> = vec![vec![Splice {
        start: 7,
        len: 0,
        text: Some(Rope::from(killed.as_str())),
    }]];
    let mut rope = Rope::from(text);
    let mut display = DisplayMap::new(&rope, TabWidth::new(4));
    let (steps, undo, _) =
        apply_in_slices(&group, &mut rope, &mut display, None, (SPLICE_WORK + 10, 7));
    assert_eq!(rope.to_string(), format!("before|{killed}after"));
    // Cursors follow the splice once, when its last piece is in.
    assert_eq!(steps.len(), 1);
    assert_eq!(
        steps[0],
        [OffsetEdit {
            start: 7,
            old_len: 0,
            new_len: killed.len()
        }]
    );
    assert_eq!(plain(&undo), [[(7, killed.len(), String::new())]]);
    check_against(&display.snapshot(), &rope.to_string(), TabWidth::new(4));
}

#[test]
fn the_work_done_grows_to_the_group_s_and_no_further() {
    let group: Vec<Batch> = (0..20)
        .map(|line| {
            vec![Splice {
                start: line * 10,
                len: 2,
                text: Some(Rope::from("abc")),
            }]
        })
        .collect();
    let counts: Vec<Counts> = group.iter().map(Counts::of).collect();
    let mut rope = Rope::from("x".repeat(300).as_str());
    let mut display = DisplayMap::new(&rope, TabWidth::new(4));
    let mut apply = GroupApply::default();
    let mut last = 0;
    let mut slices = 0;
    loop {
        let mut budget = Budget::new(SPLICE_WORK, None, PIECE);
        let ended = apply.go_on(
            &group,
            &counts,
            &mut rope,
            &mut display,
            None,
            &mut budget,
            &mut Vec::new(),
        );
        slices += 1;
        assert!(apply.done() > last, "each slice does some work");
        last = apply.done();
        if ended {
            break;
        }
    }
    assert_eq!(slices, 20);
    assert_eq!(apply.done(), work_of(&counts));
}

#[test]
fn cursors_follow_a_batch_cut_only_where_its_parts_cannot_meet_otherwise() {
    let splice = |start, len, text: &str| Splice {
        start,
        len,
        text: (!text.is_empty()).then(|| Rope::from(text)),
    };
    let steps = |batch: Batch| {
        let mut rope = Rope::from("0123456789");
        let mut display = DisplayMap::new(&rope, TabWidth::new(4));
        apply_in_slices(&[batch], &mut rope, &mut display, None, (1, PIECE)).0
    };
    // One splice a slice, but an insertion where a replacement starts stays with it.
    assert_eq!(steps(vec![splice(4, 0, "a"), splice(4, 2, "b")]).len(), 1);
    // Two replacements that meet, and splices with a byte between, may part.
    assert_eq!(steps(vec![splice(2, 2, "a"), splice(4, 2, "b")]).len(), 2);
    assert_eq!(steps(vec![splice(2, 1, "a"), splice(4, 0, "b")]).len(), 2);
}

#[test]
fn what_cursors_follow_is_handed_out_where_it_last_may_be_cut() {
    // Batches of 100 splices that all meet, a byte apart from one another, joined into one
    // run; slices of three splices stop inside a batch two times in three.
    let (batches, pairs, every) = (20, 50, 60);
    let group: Vec<Batch> = (0..batches)
        .map(|batch| {
            (0..pairs)
                .flat_map(|pair| {
                    let at = batch * every + pair;
                    [
                        Splice {
                            start: at,
                            len: 0,
                            text: Some(Rope::from("a")),
                        },
                        Splice {
                            start: at,
                            len: 1,
                            text: Some(Rope::from("b")),
                        },
                    ]
                })
                .collect()
        })
        .collect();
    let text = "x".repeat(batches * every);
    let mut rope = Rope::from(text.as_str());
    let mut display = DisplayMap::new(&rope, TabWidth::new(4));
    let work = 3 * (SPLICE_WORK + 1);
    let (steps, ..) = apply_in_slices(&group, &mut rope, &mut display, None, (work, PIECE));
    let longest = steps.iter().map(Vec::len).max().unwrap_or(0);
    assert!(longest <= 2 * pairs, "a step of {longest} splices");
    assert_eq!(
        steps.iter().map(Vec::len).sum::<usize>(),
        batches * 2 * pairs
    );
    let mut whole = Rope::from(text.as_str());
    let mut whole_display = DisplayMap::new(&whole, TabWidth::new(4));
    apply_in_slices(
        &group,
        &mut whole,
        &mut whole_display,
        None,
        (usize::MAX, PIECE),
    );
    assert_eq!(rope.to_string(), whole.to_string());
}

#[test]
fn batches_past_a_run_s_splices_join_into_several_runs_that_give_the_same_text() {
    // Batches a byte apart, each of 1000 splices, more than one run holds.
    let batches = RUN_SPLICES / 1000 + 6;
    let group: Vec<Batch> = (0..batches)
        .map(|batch| {
            (0..1000)
                .map(|at| Splice {
                    start: batch * 2001 + at * 2,
                    len: 1,
                    text: Some(Rope::from("yz")),
                })
                .collect()
        })
        .collect();
    let text = "x".repeat(batches * 2001);
    let mut rope = Rope::from(text.as_str());
    let mut display = DisplayMap::new(&rope, TabWidth::new(4));
    let (_, undo, _) = apply_in_slices(&group, &mut rope, &mut display, None, (usize::MAX, PIECE));
    assert!(undo.len() > 1, "{} runs", undo.len());
    assert!(undo.iter().all(|batch| batch.len() <= RUN_SPLICES));
    // As each batch applied on its own, the last first.
    let mut one_by_one = Rope::from(text.as_str());
    let mut one_display = DisplayMap::new(&one_by_one, TabWidth::new(4));
    for batch in group.iter().rev() {
        let alone = [batch.clone()];
        apply_in_slices(
            &alone,
            &mut one_by_one,
            &mut one_display,
            None,
            (usize::MAX, PIECE),
        );
    }
    assert_eq!(rope.to_string(), one_by_one.to_string());
}

proptest! {
    #![proptest_config(ProptestConfig { cases: cases(), ..ProptestConfig::default() })]

    /// A kill put back a slice and a piece at a time, as an undo crosses it, is the text
    /// again, with the rope's invariants and a display that matches it, and what it gives
    /// back kills it again (ADR 0119, ADR 0277).
    #[test]
    fn a_kill_put_back_in_pieces_is_the_text_again(
        text in text_strategy(150),
        (a, b) in (0usize..1200, 0usize..1200),
        work in 1usize..3000,
        piece in 1usize..600,
    ) {
        let (start, end) = (floor_boundary(&text, a.min(b)), floor_boundary(&text, a.max(b)));
        let mut rope = Rope::from(text.as_str());
        let killed = rope.slice(start..end);
        rope.delete(start..end);
        let after = rope.to_string();
        let mut display = DisplayMap::new(&rope, TabWidth::new(4));
        let group: Vec<Batch> = vec![vec![Splice {
            start,
            len: 0,
            text: (!killed.is_empty()).then_some(killed),
        }]];
        let (_, redo, _) = apply_in_slices(&group, &mut rope, &mut display, None, (work, piece));
        rope_check_against(&rope, &text);
        check_against(&display.snapshot(), &text, TabWidth::new(4));
        apply_in_slices(&redo, &mut rope, &mut display, None, (work, piece));
        rope_check_against(&rope, &after);
        check_against(&display.snapshot(), &after, TabWidth::new(4));
    }
}
