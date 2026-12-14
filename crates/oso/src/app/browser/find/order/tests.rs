//! The order of a find's matches over frames: document order, the first match from where the
//! find began, and steps round the ends (ADR 0313, "Find in frames").
//!
//! Must not depend on: CEF or the page.

use super::{Counted, first, next, row};

fn main(count: u64, slots: Vec<(usize, u64, bool)>, chosen: u64) -> Counted {
    Counted {
        parent: None,
        count,
        slots,
        chosen,
    }
}

fn child(parent: usize, count: u64, slots: Vec<(usize, u64, bool)>) -> Counted {
    Counted {
        parent: Some(parent),
        count,
        slots,
        chosen: 0,
    }
}

#[test]
fn a_frame_s_matches_go_where_its_element_is() {
    // The main frame: 1 match, frame 1, 1 match, frame 2, 1 match; frame 2 holds frame 3
    // after its first match.
    let frames = [
        main(3, vec![(1, 1, false), (2, 2, true)], 3),
        child(0, 1, vec![]),
        child(0, 2, vec![(3, 1, true)]),
        child(2, 1, vec![]),
    ];
    assert_eq!(
        row(&frames),
        [(0, 0), (1, 0), (0, 1), (2, 0), (3, 0), (2, 1), (0, 2)]
    );
}

#[test]
fn a_frame_no_slot_names_comes_after_its_parent_s_own_and_a_stray_one_is_left_out() {
    let frames = [
        main(2, vec![], 1),
        child(0, 1, vec![]),
        // Its parent is not a frame: no row reaches it.
        child(7, 4, vec![]),
        // A slot that names a frame of another parent is not followed.
        child(1, 1, vec![]),
    ];
    assert_eq!(row(&frames), [(0, 0), (0, 1), (1, 0), (3, 0)]);
    assert!(row(&[]).is_empty());
}

#[test]
fn a_slot_past_the_count_or_before_the_last_is_held_in_bounds() {
    let frames = [
        main(2, vec![(1, 9, true), (2, 0, true)], 1),
        child(0, 1, vec![]),
        child(0, 1, vec![]),
    ];
    assert_eq!(row(&frames), [(0, 0), (0, 1), (1, 0), (2, 0)]);
}

#[test]
fn the_find_begins_at_the_first_match_from_where_it_began_in_any_frame() {
    // Frame 1's element is above the view, frame 2's in it, before the main frame's chosen
    // match.
    let frames = [
        main(3, vec![(1, 1, false), (2, 2, true)], 3),
        child(0, 1, vec![]),
        child(0, 2, vec![(3, 1, true)]),
        child(2, 1, vec![]),
    ];
    let all = row(&frames);
    assert_eq!(first(&frames, &all, false).map(|i| all[i]), Some((2, 0)));
    // Backward, the last before: frame 1's, after the main frame's first and before its
    // second, which is past where the find began (chosen 1 backward means its first).
    let back = [
        main(3, vec![(1, 1, false), (2, 2, true)], 1),
        frames[1].clone(),
        frames[2].clone(),
        frames[3].clone(),
    ];
    let all = row(&back);
    assert_eq!(first(&back, &all, true).map(|i| all[i]), Some((1, 0)));
    // A nested frame goes by the side of its ancestor's element in the main frame.
    let nested_after = [
        main(0, vec![(1, 0, true)], 0),
        child(0, 0, vec![(2, 0, false)]),
        child(1, 1, vec![]),
    ];
    let all = row(&nested_after);
    assert_eq!(
        first(&nested_after, &all, false).map(|i| all[i]),
        Some((2, 0))
    );
}

#[test]
fn with_none_that_way_the_find_goes_round_and_with_none_at_all_there_is_none() {
    let frames = [main(2, vec![(1, 2, false)], 0), child(0, 1, vec![])];
    let all = row(&frames);
    assert_eq!(first(&frames, &all, false), Some(0));
    assert_eq!(first(&frames, &all, true), Some(2));
    let none = [main(0, vec![], 0)];
    assert_eq!(first(&none, &row(&none), false), None);
}

#[test]
fn steps_go_round_the_ends() {
    let all = [(0, 0), (1, 0), (0, 1)];
    assert_eq!(next(&all, 0, false), Some(1));
    assert_eq!(next(&all, 2, false), Some(0));
    assert_eq!(next(&all, 0, true), Some(2));
    assert_eq!(next(&[], 0, true), None);
}
