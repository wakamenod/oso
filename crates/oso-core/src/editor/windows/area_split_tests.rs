//! The person's splits inside the browser area (ADR 0234, amendment of 2026-12-07): C-x 2, 3, 1
//! and 0 there, where new pages go among columns, the area's width and its splits over a
//! restart.
//!
//! Must not depend on: the host's window or the browser.

use super::*;
use crate::editor::{AreaLayout, NoWindow};

fn outer(editor: &Editor, window: WindowId) -> crate::frame::CellRect {
    editor.regions(window).unwrap().outer()
}

/// The area's windows `a` above `c` beside `b` above `d`, from a page in `a`.
fn two_by_two(editor: &mut Editor) -> [WindowId; 4] {
    let a = placed(editor, "*web: a*");
    editor.select_window(a);
    let b = editor.split_area_window(Way::Across, true).unwrap();
    editor.select_window(a);
    let c = editor.split_area_window(Way::Down, true).unwrap();
    editor.select_window(b);
    let d = editor.split_area_window(Way::Down, true).unwrap();
    [a, b, c, d]
}

#[test]
fn c_x_2_and_c_x_3_split_an_area_window_inside_the_area() {
    let mut editor = editor(40, 200);
    let first = selected(&editor);
    let tiling = editor.tiling();
    let a = placed(&mut editor, "*web: a*");
    editor.select_window(a);
    let b = editor.split_area_window(Way::Down, true).unwrap();
    assert_eq!(selected(&editor), b, "the new window is selected");
    assert_eq!(shows(&editor, b), "*web: a*", "showing the same page");
    assert_eq!(editor.area_windows(), [a, b]);
    assert_eq!(outer(&editor, b).row, outer(&editor, a).rows);
    let c = editor.split_area_window(Way::Across, true).unwrap();
    assert_eq!(editor.area_windows(), [a, b, c]);
    let (left, right) = (outer(&editor, b), outer(&editor, c));
    assert_eq!((left.column, left.columns + right.columns), (120, 80));
    assert_eq!(right.column, left.column + left.columns);
    assert_eq!(right.row, left.row);
    assert!(editor.regions(b).unwrap().divider.is_some(), "between them");
    assert_eq!(editor.tiling(), tiling, "the tree is left alone");
    assert_eq!(outer(&editor, first).columns, 120);
    // From the tree, there is nothing of the area's to split.
    editor.select_window(first);
    assert_eq!(
        editor.split_area_window(Way::Down, true),
        Err(crate::frame::TooSmall)
    );
    assert_eq!(editor.area_windows(), [a, b, c]);
}

#[test]
fn c_x_0_after_c_x_3_in_the_area_selects_the_window_it_split() {
    let mut editor = editor(40, 200);
    let first = selected(&editor);
    let a = placed(&mut editor, "*web: a*");
    editor.select_window(a);
    let whole = outer(&editor, a);
    let b = editor.split_area_window(Way::Across, true).unwrap();
    editor.delete_window().unwrap();
    assert_eq!(editor.area_windows(), [a]);
    assert_eq!(
        selected(&editor),
        a,
        "never the tree's window selected before it"
    );
    assert_eq!(outer(&editor, a), whole);
    assert!(editor.window_by_id(b).is_none());
    editor.delete_window().unwrap();
    assert!(!editor.area_shown());
    assert_eq!(selected(&editor), first);
}

#[test]
fn c_x_0_in_the_area_selects_its_window_selected_last_else_used_last() {
    let mut editor = editor(40, 200);
    let first = selected(&editor);
    let a = placed(&mut editor, "*web: a*");
    let b = placed(&mut editor, "*web: b*");
    editor.select_window(a);
    editor.select_window(b);
    let c = placed(&mut editor, "*web: c*");
    assert_eq!(selected(&editor), b);
    // `c` was given a page after `a` was selected: selection goes first.
    editor.delete_window().unwrap();
    assert_eq!(editor.area_windows(), [a, c]);
    assert_eq!(selected(&editor), a);
    editor.delete_window().unwrap();
    assert_eq!(selected(&editor), c);
    editor.delete_window().unwrap();
    assert!(!editor.area_shown());
    assert_eq!(selected(&editor), first);
}

#[test]
fn c_x_0_in_the_area_with_its_others_never_selected_selects_the_one_used_last() {
    let mut editor = editor(40, 200);
    let a = placed(&mut editor, "*web: a*");
    let b = placed(&mut editor, "*web: b*");
    let c = placed(&mut editor, "*web: c*");
    editor.select_window(b);
    editor.delete_window().unwrap();
    assert_eq!(editor.area_windows(), [a, c]);
    assert_eq!(selected(&editor), c, "given its page after a's");
}

#[test]
fn windmove_and_c_x_o_go_through_the_areas_columns() {
    let mut editor = editor(40, 200);
    let first = selected(&editor);
    let [a, b, c, d] = two_by_two(&mut editor);
    assert_eq!(editor.area_windows(), [a, c, b, d]);
    use crate::frame::Side;
    editor.windmove(Side::Left).unwrap();
    assert_eq!(selected(&editor), c);
    editor.windmove(Side::Up).unwrap();
    assert_eq!(selected(&editor), a);
    editor.windmove(Side::Right).unwrap();
    assert_eq!(selected(&editor), b);
    editor.windmove(Side::Down).unwrap();
    assert_eq!(selected(&editor), d);
    editor.select_window(a);
    editor.windmove(Side::Left).unwrap();
    assert_eq!(selected(&editor), first);
    let mut order = Vec::new();
    for _ in 0..5 {
        editor.other_window(1);
        order.push(selected(&editor));
    }
    assert_eq!(order, [a, c, b, d, first]);
}

#[test]
fn c_x_1_in_the_area_makes_its_window_the_areas_only_one() {
    let mut editor = editor(40, 200);
    let first = selected(&editor);
    let tiling = editor.tiling();
    let [a, _, _, d] = two_by_two(&mut editor);
    assert!(editor.delete_other_area_windows());
    assert_eq!(editor.area_windows(), [d]);
    assert_eq!(selected(&editor), d);
    let area = outer(&editor, d);
    assert_eq!((area.column, area.columns, area.rows), (120, 80, 39));
    assert_eq!(editor.tiling(), tiling, "the tree is left alone");
    assert_eq!(editor.window_by_id(a).map(|w| w.id()), None);
    assert!(!editor.delete_other_area_windows(), "one window left");
    editor.select_window(first);
    let b = placed(&mut editor, "*web: b*");
    assert!(
        !editor.delete_other_area_windows(),
        "from the tree, nothing"
    );
    assert_eq!(editor.area_windows(), [d, b]);
}

#[test]
fn a_new_page_goes_below_the_areas_columns_across_its_width() {
    let mut editor = editor(40, 200);
    let a = placed(&mut editor, "*web: a*");
    editor.select_window(a);
    let b = editor.split_area_window(Way::Across, true).unwrap();
    editor.select_window(a);
    // In a column, `C-x }` widens it among the area's, the area's share kept.
    editor.resize_window(Way::Across, 4).unwrap();
    assert_eq!(outer(&editor, a).columns, 44);
    assert_eq!(editor.area_share(), AreaShare::DEFAULT);
    let c = placed(&mut editor, "*web: c*");
    assert_eq!(selected(&editor), a, "the selection stays");
    assert_eq!(editor.area_windows(), [a, b, c]);
    let below = outer(&editor, c);
    assert_eq!((below.column, below.columns), (120, 80));
    assert_eq!(below.row, outer(&editor, a).rows);
    assert!(
        rows(&editor, a).abs_diff(below.rows) <= 1,
        "the top rows shared"
    );
    assert_eq!(outer(&editor, a).columns, 44, "the columns kept");
    // Across the area's width, `C-x }` moves the area's border.
    editor.select_window(c);
    editor.resize_window(Way::Across, 3).unwrap();
    assert_eq!(outer(&editor, c).columns, 83);
    assert_ne!(editor.area_share(), AreaShare::DEFAULT);
}

#[test]
fn the_areas_width_is_all_its_columns() {
    let mut editor = editor(40, 200);
    let a = placed(&mut editor, "*web: a*");
    editor.select_window(a);
    let b = editor.split_area_window(Way::Across, true).unwrap();
    editor.resize_area(3).unwrap();
    let span = outer(&editor, a).columns + outer(&editor, b).columns;
    assert_eq!(span, 83);
    assert_eq!(outer(&editor, a).column, 117);
    // Narrowed, both columns keep the narrowest a split leaves.
    while editor.resize_area(-3).is_ok() {}
    let span = outer(&editor, a).columns + outer(&editor, b).columns;
    assert!(span >= AREA_LEAST, "{span}");
    assert!(editor.regions(a).unwrap().has_cells());
    assert!(editor.regions(b).unwrap().has_cells());
    assert!(outer(&editor, b).columns >= 10);
}

#[test]
fn with_columns_and_no_room_the_window_used_least_recently_takes_the_page() {
    let mut editor = editor(12, 200);
    let first = selected(&editor);
    let a = placed(&mut editor, "*web: a*");
    editor.select_window(a);
    let b = editor.split_area_window(Way::Across, true).unwrap();
    editor.select_window(first);
    // The columns take 3 rows, as one window does: two more fit in 11.
    let c = placed(&mut editor, "*web: c*");
    let d = placed(&mut editor, "*web: d*");
    assert_eq!(editor.area_windows(), [a, b, c, d]);
    let e = page(&mut editor, "*web: e*");
    let placed = editor.place_page(e).unwrap();
    assert_eq!(
        placed,
        Placed::Reused {
            window: a,
            replaced: editor.window_by_id(b).unwrap().buffer(),
        }
    );
    assert_eq!(shows(&editor, a), "*web: e*");
    assert_eq!(editor.area_windows(), [a, b, c, d]);
}

#[test]
fn two_of_the_areas_windows_trade_places_and_the_tree_is_never_one() {
    use crate::frame::Side;
    let mut editor = editor(40, 200);
    let first = selected(&editor);
    let [a, b, c, _] = two_by_two(&mut editor);
    editor.select_window(a);
    let (left, right) = (outer(&editor, a), outer(&editor, b));
    editor.windmove_swap_states(Side::Right).unwrap();
    assert_eq!((outer(&editor, a), outer(&editor, b)), (right, left));
    assert_eq!(selected(&editor), a);
    editor.select_window(c);
    assert_eq!(
        editor.windmove_swap_states(Side::Left),
        Err(NoWindow(Side::Left))
    );
    assert!(editor.in_area(c));
    assert!(!editor.in_area(first));
}

#[test]
fn the_areas_splits_are_handed_over_and_taken_as_they_were() {
    let mut editor = editor(40, 200);
    let [a, b, c, d] = two_by_two(&mut editor);
    editor.select_window(c);
    editor.resize_window(Way::Down, 3).unwrap();
    let layout = editor.area_layout().unwrap();
    assert_eq!(layout.pages.len(), 4);
    assert_eq!(layout.selected, Some(1));
    let mut new = self::editor(40, 200);
    let pages: Vec<BufferId> = (0..4)
        .map(|n| page(&mut new, &format!("*web: {n}*")))
        .collect();
    let taken = new.set_area_layout(&AreaLayout {
        pages,
        ..layout.clone()
    });
    assert_eq!(taken.len(), 4);
    assert_eq!(new.area_layout().unwrap().tiling, layout.tiling);
    for (old, new_id) in [a, c, b, d].into_iter().zip(&taken) {
        assert_eq!(outer(&new, *new_id), outer(&editor, old));
    }
    assert_eq!(selected(&new), taken[1]);
    // A tiling the tree would refuse, as one with a weight of 0, stacks the pages evenly.
    let mut crooked = self::editor(40, 200);
    let pages: Vec<BufferId> = (0..2)
        .map(|n| page(&mut crooked, &format!("*web: {n}*")))
        .collect();
    let zero = crate::frame::Tiling::Run {
        way: Way::Across,
        children: vec![
            (0, crate::frame::Tiling::Window),
            (1, crate::frame::Tiling::Window),
        ],
    };
    let taken = crooked.set_area_layout(&AreaLayout {
        pages,
        tiling: zero,
        selected: Some(1),
        hidden: false,
    });
    assert_eq!(taken.len(), 2);
    assert_eq!(outer(&crooked, taken[0]).columns, 80, "stacked");
    assert_ne!(selected(&crooked), taken[1], "its selection not taken");
}
