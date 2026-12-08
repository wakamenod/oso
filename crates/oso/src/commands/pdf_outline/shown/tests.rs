//! Tests of which lines of a PDF's outline show (ADR 0231, step 5d-2), each case as Emacs's
//! `outline-mode` left the same outline when run on it with pdf-tools' settings: `TAB`, `d`,
//! `s`, `a` and `Q`, `u`, `f` and `b` with counts and at the ends, and `.`'s path.
//!
//! Must not depend on: the editor or the buffer.

use super::{
    AT_TOP, NO_NEXT, NO_PREVIOUS, hidden_runs, hide_sublevels, hide_subtree, parent, same_level,
    show_children, show_subtree, toggle_children, up_heading,
};

#[cfg(any(unix, windows))]
use super::open_path;

/// `A`, `A1`, `A1x`, `A2`, `B`, `B1`, `C`: each line's depth.
const DEPTHS: [u8; 7] = [0, 1, 2, 1, 0, 1, 0];

/// The lines that show, as `1` for a shown line and `0` for a hidden one.
fn rows(shown: &[bool]) -> String {
    shown
        .iter()
        .map(|&shows| if shows { '1' } else { '0' })
        .collect()
}

fn all() -> [bool; 7] {
    [true; 7]
}

#[test]
fn tab_hides_the_children_shown_and_then_shows_only_the_children() {
    let mut shown = all();
    toggle_children(&DEPTHS, &mut shown, 0);
    assert_eq!(rows(&shown), "1000111");
    toggle_children(&DEPTHS, &mut shown, 0);
    assert_eq!(rows(&shown), "1101111", "A1x stays hidden under A1");
    toggle_children(&DEPTHS, &mut shown, 0);
    assert_eq!(rows(&shown), "1000111");
    // With A1's own subtree hidden, A's children still show, so TAB hides them.
    let mut shown = all();
    hide_subtree(&DEPTHS, &mut shown, 1);
    toggle_children(&DEPTHS, &mut shown, 0);
    assert_eq!(rows(&shown), "1000111");
}

#[test]
fn d_hides_a_subtree_s_shows_it_and_a_leaf_has_none() {
    let mut shown = all();
    hide_subtree(&DEPTHS, &mut shown, 0);
    assert_eq!(rows(&shown), "1000111");
    show_subtree(&DEPTHS, &mut shown, 0);
    assert_eq!(rows(&shown), "1111111");
    hide_subtree(&DEPTHS, &mut shown, 2);
    toggle_children(&DEPTHS, &mut shown, 2);
    assert_eq!(rows(&shown), "1111111", "A1x has no lines under it");
    // A hidden subtree's TAB shows the children only.
    hide_subtree(&DEPTHS, &mut shown, 0);
    toggle_children(&DEPTHS, &mut shown, 0);
    assert_eq!(rows(&shown), "1101111");
}

#[test]
fn q_keeps_the_top_levels_and_shows_their_lines_again() {
    let mut shown = all();
    hide_sublevels(&DEPTHS, &mut shown, 1);
    assert_eq!(rows(&shown), "1000101");
    hide_sublevels(&DEPTHS, &mut shown, 2);
    assert_eq!(rows(&shown), "1101111");
    hide_sublevels(&DEPTHS, &mut shown, 4);
    assert_eq!(rows(&shown), "1111111");
    // After Q, TAB on B shows B1, and A's children show again with A1x hidden.
    hide_sublevels(&DEPTHS, &mut shown, 1);
    toggle_children(&DEPTHS, &mut shown, 4);
    assert_eq!(rows(&shown), "1000111");
    hide_sublevels(&DEPTHS, &mut shown, 1);
    show_children(&DEPTHS, &mut shown, 0);
    assert_eq!(rows(&shown), "1101101");
}

#[test]
#[cfg(any(unix, windows))]
fn the_path_to_a_hidden_line_shows_the_children_of_each_line_above_it() {
    let mut shown = all();
    hide_sublevels(&DEPTHS, &mut shown, 1);
    open_path(&DEPTHS, &mut shown, 2);
    assert_eq!(rows(&shown), "1111101", "B stays as it was");
    let mut shown = all();
    open_path(&DEPTHS, &mut shown, 5);
    assert_eq!(rows(&shown), "1111111", "a shown line changes nothing");
}

#[test]
fn u_goes_up_as_many_levels_as_there_are_and_says_so_only_at_the_top() {
    assert_eq!(up_heading(&DEPTHS, 2, 1), Ok(1));
    assert_eq!(up_heading(&DEPTHS, 1, 1), Ok(0));
    assert_eq!(up_heading(&DEPTHS, 0, 1), Err(AT_TOP));
    assert_eq!(up_heading(&DEPTHS, 2, 2), Ok(0));
    assert_eq!(up_heading(&DEPTHS, 2, 5), Ok(0));
    assert_eq!(up_heading(&DEPTHS, 2, 0), Ok(2));
    assert_eq!(up_heading(&DEPTHS, 2, -1), Ok(2));
    assert_eq!(up_heading(&DEPTHS, 0, 0), Err(AT_TOP));
    assert_eq!(parent(&DEPTHS, 5), Some(4));
}

#[test]
fn f_and_b_go_to_siblings_as_far_as_there_are_and_then_say_so() {
    assert_eq!(same_level(&DEPTHS, 0, 1, true), (4, None));
    assert_eq!(same_level(&DEPTHS, 4, 1, true), (6, None));
    assert_eq!(same_level(&DEPTHS, 6, 1, true), (6, Some(NO_NEXT)));
    assert_eq!(same_level(&DEPTHS, 0, 1, false), (0, Some(NO_PREVIOUS)));
    assert_eq!(same_level(&DEPTHS, 3, 1, false), (1, None));
    assert_eq!(
        same_level(&DEPTHS, 1, 2, true),
        (3, Some(NO_NEXT)),
        "A2 is A1's last sibling: B is not"
    );
    assert_eq!(same_level(&DEPTHS, 0, 0, true), (0, None));
    assert_eq!(same_level(&DEPTHS, 4, -1, false), (4, None));
}

#[test]
fn the_hidden_lines_come_in_runs() {
    let shown = [true, false, false, true, true, false, true, false];
    assert_eq!(hidden_runs(&shown), [1..3, 5..6, 7..8]);
    assert!(hidden_runs(&all()).is_empty());
}
