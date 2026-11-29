//! Tests of a window split at the left of an area (ADR 0122, step 6b): it takes the columns
//! asked for beside a window, a run's window or a whole pair, and gives them back to the right.
//!
//! Must not depend on: `editor`.

use super::*;

#[test]
fn a_window_split_at_the_left_takes_its_columns_first() {
    let mut splits = Splits::new(A);
    let frame = lay(&splits, 41, 120);
    splits.split_aside(A, B, Way::Across, 40, &frame).unwrap();
    let frame = lay(&splits, 41, 120);
    assert_eq!(splits.iter().collect::<Vec<_>>(), [B, A]);
    assert_eq!(outer(&frame, B), rect(0, 0, 40, 40));
    assert!(frame.regions(B).unwrap().divider.is_some());
    assert_eq!(outer(&frame, A), rect(0, 40, 40, 80));
    // Gone, its columns go back to the window at its right.
    assert!(splits.remove_toward_next(B, &frame));
    let frame = lay(&splits, 41, 120);
    assert_eq!(outer(&frame, A), rect(0, 0, 40, 120));
}

#[test]
fn in_a_run_across_it_goes_before_its_window_and_gives_back_to_it() {
    let (mut splits, frame) = two(Way::Across);
    // A has 41 columns, B 40.
    splits.split_aside(B, C, Way::Across, 20, &frame).unwrap();
    let frame = lay(&splits, 41, 81);
    assert_eq!(splits.iter().collect::<Vec<_>>(), [A, C, B]);
    assert_eq!(outer(&frame, A), rect(0, 0, 40, 41));
    assert_eq!(outer(&frame, C), rect(0, 41, 40, 20));
    assert_eq!(outer(&frame, B), rect(0, 61, 40, 20));
    assert!(splits.remove_toward_next(C, &frame));
    let frame = lay(&splits, 41, 81);
    assert_eq!(outer(&frame, A), rect(0, 0, 40, 41), "A keeps its columns");
    assert_eq!(outer(&frame, B), rect(0, 41, 40, 40));
}

#[test]
fn beside_a_pair_it_goes_at_the_left_of_the_whole_pair() {
    let mut splits = Splits::new(A);
    let frame = lay(&splits, 41, 160);
    splits.pair(A, Way::Across, B, &frame).unwrap();
    let frame = lay(&splits, 41, 160);
    splits.split_aside(B, C, Way::Across, 40, &frame).unwrap();
    let frame = lay(&splits, 41, 160);
    assert_eq!(splits.iter().collect::<Vec<_>>(), [C, A, B]);
    assert_eq!(outer(&frame, C), rect(0, 0, 40, 40));
    // The pair shares the rest.
    assert_eq!(outer(&frame, A), rect(0, 40, 40, 60));
    assert_eq!(outer(&frame, B), rect(0, 100, 40, 60));
}

#[test]
fn beside_a_window_of_a_run_down_it_takes_that_window_s_rows_only() {
    let (mut splits, frame) = two(Way::Down);
    splits.split_aside(B, C, Way::Across, 30, &frame).unwrap();
    let frame = lay(&splits, 41, 81);
    assert_eq!(outer(&frame, A), rect(0, 0, 20, 81));
    assert_eq!(outer(&frame, C), rect(20, 0, 20, 30));
    assert_eq!(outer(&frame, B), rect(20, 30, 20, 51));
}

#[test]
fn it_leaves_the_area_its_smallest_and_refuses_with_no_room() {
    let mut splits = Splits::new(A);
    let frame = lay(&splits, 41, 30);
    // 30 columns: the area keeps 10, the new window takes the other 20.
    splits.split_aside(A, B, Way::Across, 40, &frame).unwrap();
    let frame = lay(&splits, 41, 30);
    assert_eq!(outer(&frame, B).columns, 20);
    let mut splits = Splits::new(A);
    let frame = lay(&splits, 41, 20);
    assert_eq!(
        splits.split_aside(A, B, Way::Across, 40, &frame),
        Err(TooSmall)
    );
    assert_eq!(
        splits.split_aside(A, A, Way::Across, 5, &frame),
        Err(TooSmall),
        "a window already there"
    );
}

/// The floating terminal's window (ADR 0202): 30% of the rows, below everything.
const THIRTY: crate::frame::Percent = crate::frame::Percent::new(30);

#[test]
fn a_window_below_all_takes_its_share_of_the_rows_across_the_whole_width() {
    // Side by side, A and B both end above it.
    let (mut splits, frame) = two(Way::Across);
    splits.split_below_all(C, THIRTY, &frame).unwrap();
    let frame = lay(&splits, 41, 81);
    assert_eq!(splits.iter().collect::<Vec<_>>(), [A, B, C]);
    assert_eq!(outer(&frame, C), rect(28, 0, 12, 81));
    assert_eq!(outer(&frame, A), rect(0, 0, 28, 41));
    assert_eq!(outer(&frame, B), rect(0, 41, 28, 40));
    // Gone, its rows go back above.
    assert!(splits.remove(C, &frame));
    let frame = lay(&splits, 41, 81);
    assert_eq!(outer(&frame, A), rect(0, 0, 40, 41));
}

#[test]
fn below_a_run_down_it_is_one_more_child_and_the_others_keep_their_proportions() {
    let (mut splits, frame) = two(Way::Down);
    // A has 20 rows, B 20.
    splits.split_below_all(C, THIRTY, &frame).unwrap();
    let frame = lay(&splits, 41, 81);
    assert_eq!(splits.iter().collect::<Vec<_>>(), [A, B, C]);
    assert_eq!(outer(&frame, C).rows, 12);
    assert_eq!(outer(&frame, C).row + 12, 40);
    assert_eq!(outer(&frame, A).rows, outer(&frame, B).rows);
    assert_eq!(outer(&frame, A).rows + outer(&frame, B).rows, 28);
}

#[test]
fn a_window_below_all_is_refused_with_too_few_rows_and_for_one_in_the_tree() {
    let mut splits = Splits::new(A);
    // 4 tiled rows: 30% is 1, fewer than a window keeps.
    let frame = lay(&splits, 5, 81);
    assert_eq!(splits.split_below_all(B, THIRTY, &frame), Err(TooSmall));
    let frame = lay(&splits, 41, 81);
    assert_eq!(splits.split_below_all(A, THIRTY, &frame), Err(TooSmall));
    // The windows above keep their smallest: 6 rows leave 3 below.
    let frame = lay(&splits, 7, 81);
    splits
        .split_below_all(B, crate::frame::Percent::new(90), &frame)
        .unwrap();
    let frame = lay(&splits, 7, 81);
    assert_eq!(outer(&frame, A).rows, 3);
    assert_eq!(outer(&frame, B).rows, 3);
}

#[test]
fn shown_and_gone_again_and_again_the_windows_above_keep_their_rows() {
    let (mut splits, frame) = two(Way::Down);
    let rows = |frame: &FrameLayout| (outer(frame, A).rows, outer(frame, B).rows);
    let before = rows(&frame);
    for round in 0..3 {
        let frame = lay(&splits, 41, 81);
        splits.split_below_all(C, THIRTY, &frame).unwrap();
        let frame = lay(&splits, 41, 81);
        assert!(splits.remove(C, &frame));
        let frame = lay(&splits, 41, 81);
        assert_eq!(rows(&frame), before, "round {round}");
    }
    // A window split from it since is an ordinary window, its rows going as any's.
    let frame = lay(&splits, 41, 81);
    splits.split_below_all(C, THIRTY, &frame).unwrap();
    let frame = lay(&splits, 41, 81);
    splits.split(C, Way::Across, D, &frame).unwrap();
    let frame = lay(&splits, 41, 81);
    assert!(splits.remove(C, &frame));
    assert_eq!(splits.iter().collect::<Vec<_>>(), [A, B, D]);
}
