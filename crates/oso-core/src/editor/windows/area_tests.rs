//! The browser area on the editor (ADR 0234): its cells, where pages go, and what the window
//! commands do around it.
//!
//! Must not depend on: the host's window or the browser.

use super::{AreaShare, Placed};
use crate::buffer::{Buffer, BufferId};
use crate::editor::Editor;
use crate::frame::{AREA_LEAST, FrameSize, Way};
use crate::window::WindowId;

fn editor(rows: usize, columns: usize) -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", "one\ntwo\n"));
    editor.set_frame_size(FrameSize { rows, columns });
    editor
}

fn page(editor: &mut Editor, name: &str) -> BufferId {
    editor.add_buffer(Buffer::page(name))
}

fn selected(editor: &Editor) -> WindowId {
    editor.window().id()
}

fn placed(editor: &mut Editor, name: &str) -> WindowId {
    let buffer = page(editor, name);
    editor.place_page(buffer).expect("a page").window()
}

fn shows(editor: &Editor, window: WindowId) -> &str {
    let buffer = editor.window_by_id(window).unwrap().buffer();
    editor.buffer(buffer).unwrap().name()
}

fn rows(editor: &Editor, window: WindowId) -> usize {
    editor.regions(window).unwrap().outer().rows
}

#[test]
fn a_first_page_shows_the_area_at_the_right_two_fifths_wide() {
    let mut editor = editor(40, 200);
    let first = selected(&editor);
    let tiling = editor.tiling();
    let window = placed(&mut editor, "*web: a*");
    assert!(editor.area_shown());
    assert_eq!(editor.area_windows(), [window]);
    assert_eq!(selected(&editor), first, "the selection stays");
    assert_eq!(editor.tiling(), tiling, "not in the tree");
    let area = editor.regions(window).unwrap().outer();
    assert_eq!((area.column, area.columns), (120, 80));
    let tree = *editor.regions(first).unwrap();
    assert_eq!(
        tree.divider.map(|d| d.column),
        Some(119),
        "the tree's divider"
    );
    assert_eq!(
        editor.frame().windows().last().unwrap().0,
        window,
        "listed last"
    );
    assert_eq!(editor.area_share(), AreaShare::DEFAULT);
}

#[test]
fn new_pages_go_below_and_share_the_rows() {
    let mut editor = editor(40, 200);
    let first = selected(&editor);
    let a = placed(&mut editor, "*web: a*");
    let b = placed(&mut editor, "*web: b*");
    let c = placed(&mut editor, "*web: c*");
    assert_eq!(editor.area_windows(), [a, b, c]);
    assert_eq!(selected(&editor), first);
    let heights: Vec<usize> = [a, b, c].iter().map(|w| rows(&editor, *w)).collect();
    assert_eq!(heights.iter().sum::<usize>(), 39);
    assert!(heights.iter().all(|h| (12..=14).contains(h)), "{heights:?}");
    let tops: Vec<usize> = [a, b, c]
        .iter()
        .map(|w| editor.regions(*w).unwrap().text.row)
        .collect();
    assert!(tops.is_sorted(), "{tops:?}");
}

#[test]
fn with_no_room_the_window_used_least_recently_takes_the_page() {
    // 12 rows: 11 tiled, room for 3 windows of 3 rows.
    let mut editor = editor(12, 200);
    let first = selected(&editor);
    let a = placed(&mut editor, "*web: a*");
    let b = placed(&mut editor, "*web: b*");
    let c = placed(&mut editor, "*web: c*");
    let d = page(&mut editor, "*web: d*");
    let a_buffer = editor.window_by_id(a).unwrap().buffer();
    assert_eq!(
        editor.place_page(d),
        Some(Placed::Reused {
            window: a,
            replaced: a_buffer
        })
    );
    assert_eq!(editor.area_windows(), [a, b, c]);
    assert_eq!(shows(&editor, a), "*web: d*");
    assert_eq!(selected(&editor), first);
    // A selection counts as a use: `a`, given `d`, is the least recent now.
    editor.select_window(b);
    editor.select_window(first);
    editor.select_window(c);
    editor.select_window(first);
    let e = page(&mut editor, "*web: e*");
    assert_eq!(editor.place_page(e).map(Placed::window), Some(a));
    let f = page(&mut editor, "*web: f*");
    assert_eq!(editor.place_page(f).map(Placed::window), Some(b));
}

#[test]
fn only_a_pages_buffer_is_placed() {
    let mut editor = editor(40, 200);
    let text = editor.add_buffer(Buffer::from_text("file", "x\n"));
    assert_eq!(editor.place_page(text), None);
    assert!(!editor.area_shown());
}

#[test]
fn a_buffer_not_a_page_goes_to_the_tree_from_the_area() {
    let mut editor = editor(40, 200);
    let first = selected(&editor);
    let window = placed(&mut editor, "*web: a*");
    let other = page(&mut editor, "*web: b*");
    let text = editor.add_buffer(Buffer::from_text("file", "x\n"));
    editor.select_window(window);
    // A page shows in the area's window.
    editor.show(other);
    assert_eq!(selected(&editor), window);
    assert_eq!(shows(&editor, window), "*web: b*");
    // Anything else goes to the tree's window selected last, which is selected.
    editor.show(text);
    assert_eq!(selected(&editor), first);
    assert_eq!(shows(&editor, first), "file");
    assert_eq!(shows(&editor, window), "*web: b*");
    // `show_in` the area's window does the same.
    let scratch = editor.add_buffer(Buffer::from_text("other", ""));
    editor.show_in(window, scratch);
    assert_eq!(shows(&editor, window), "*web: b*");
    assert_eq!(shows(&editor, first), "other");
}

#[test]
fn delete_window_in_the_area_hides_it_on_its_last_window() {
    let mut editor = editor(40, 200);
    let first = selected(&editor);
    let a = placed(&mut editor, "*web: a*");
    let b = placed(&mut editor, "*web: b*");
    editor.select_window(b);
    editor.delete_window().unwrap();
    assert_eq!(editor.area_windows(), [a]);
    assert_eq!(selected(&editor), first, "the tree's window selected last");
    assert_eq!(rows(&editor, a), 39);
    editor.select_window(a);
    editor.delete_window().unwrap();
    assert!(!editor.area_shown());
    assert_eq!(selected(&editor), first);
    assert!(editor.window_by_id(a).is_none(), "out of the frame");
    let tree = editor.regions(first).unwrap().outer();
    assert_eq!(tree.columns, 200);
    // Shown again as it was.
    assert!(editor.set_area_shown(true));
    assert_eq!(editor.area_windows(), [a]);
    assert_eq!(shows(&editor, a), "*web: a*");
    assert_eq!(selected(&editor), first);
}

#[test]
fn a_hidden_area_shows_again_for_a_new_page() {
    let mut editor = editor(40, 200);
    let a = placed(&mut editor, "*web: a*");
    assert!(editor.set_area_shown(false));
    assert!(!editor.set_area_shown(false), "hidden already");
    let b = placed(&mut editor, "*web: b*");
    assert_eq!(editor.area_windows(), [a, b]);
}

#[test]
fn an_area_with_no_window_does_not_show() {
    let mut editor = editor(40, 200);
    assert!(!editor.set_area_shown(true));
    assert!(!editor.area_shown());
}

#[test]
fn delete_other_windows_in_the_tree_keeps_the_area() {
    let mut editor = editor(40, 200);
    let first = selected(&editor);
    editor.split_window(Way::Down, false).unwrap();
    let a = placed(&mut editor, "*web: a*");
    assert!(editor.delete_other_windows());
    assert_eq!(editor.area_windows(), [a]);
    assert_eq!(selected(&editor), first);
}

#[test]
fn the_trees_commands_act_on_the_tree_from_the_area() {
    let mut editor = editor(40, 200);
    let first = selected(&editor);
    let a = placed(&mut editor, "*web: a*");
    editor.select_window(a);
    let new = editor.split_window(Way::Down, false).unwrap();
    assert_eq!(editor.splits.iter().collect::<Vec<_>>(), [first, new]);
    assert_eq!(editor.area_windows(), [a]);
}

#[test]
fn killing_a_page_closes_its_windows_in_the_area() {
    let mut editor = editor(40, 200);
    let first = selected(&editor);
    let a = placed(&mut editor, "*web: a*");
    let b = placed(&mut editor, "*web: b*");
    let a_buffer = editor.window_by_id(a).unwrap().buffer();
    editor.select_window(a);
    editor.kill_buffer(a_buffer);
    assert_eq!(editor.area_windows(), [b]);
    assert_eq!(selected(&editor), first);
    assert_eq!(rows(&editor, b), 39);
    let b_buffer = editor.window_by_id(b).unwrap().buffer();
    editor.kill_buffer(b_buffer);
    assert!(!editor.area_shown());
    assert!(!editor.set_area_shown(true), "nothing left to show");
}

#[test]
fn killing_a_page_of_a_hidden_area_forgets_its_window() {
    let mut editor = editor(40, 200);
    let a = placed(&mut editor, "*web: a*");
    let b = placed(&mut editor, "*web: b*");
    let b_buffer = editor.window_by_id(b).unwrap().buffer();
    editor.set_area_shown(false);
    editor.kill_buffer(b_buffer);
    assert!(editor.set_area_shown(true));
    assert_eq!(editor.area_windows(), [a]);
}

#[test]
fn a_narrow_frame_narrows_the_area_then_gives_it_no_cells() {
    let mut editor = editor(40, 60);
    let first = selected(&editor);
    let a = placed(&mut editor, "*web: a*");
    let columns = editor.regions(a).unwrap().outer().columns;
    assert_eq!(columns, AREA_LEAST, "its share would be 24 of 60");
    assert!(editor.area_has_cells());
    editor.set_frame_size(FrameSize {
        rows: 40,
        columns: 30,
    });
    assert!(editor.area_shown());
    assert!(!editor.area_has_cells());
    assert_eq!(editor.regions(first).unwrap().outer().columns, 30);
    editor.select_window(a);
    assert_eq!(selected(&editor), first, "no cells, not selected");
    editor.set_frame_size(FrameSize {
        rows: 40,
        columns: 200,
    });
    assert!(editor.area_has_cells());
    assert_eq!(editor.regions(a).unwrap().outer().columns, 80);
}

#[test]
fn resize_area_moves_the_border_and_gives_the_share() {
    let mut editor = editor(40, 200);
    let first = selected(&editor);
    let a = placed(&mut editor, "*web: a*");
    let share = editor.resize_area(3).unwrap();
    assert_eq!(share.get(), 4_150);
    assert_eq!(editor.regions(a).unwrap().outer().columns, 83);
    assert_eq!(editor.area_share(), share);
    editor.resize_area(-6).unwrap();
    assert_eq!(editor.regions(a).unwrap().outer().columns, 77);
    // No narrower than its least, no wider than leaves the tree its own.
    editor.resize_area(-1_000).unwrap();
    assert_eq!(editor.regions(a).unwrap().outer().columns, AREA_LEAST);
    assert!(editor.resize_area(-3).is_err());
    // 9/10 of the frame at most, the tree keeping the rest.
    editor.resize_area(1_000).unwrap();
    assert_eq!(editor.regions(a).unwrap().outer().columns, 180);
    let tree = editor.regions(first).unwrap().outer().columns;
    assert_eq!(tree, 20);
    assert!(editor.resize_area(3).is_err());
    // From the area's window, `C-x }` does it.
    editor.select_window(a);
    editor.resize_window(Way::Across, -10).unwrap();
    assert_eq!(editor.regions(a).unwrap().outer().columns, 200 - tree - 10);
}

#[test]
fn a_share_set_lays_the_area_out_again() {
    let mut editor = editor(40, 200);
    let a = placed(&mut editor, "*web: a*");
    editor.set_area_share(AreaShare::new(5_000).unwrap());
    assert_eq!(editor.regions(a).unwrap().outer().columns, 100);
    assert_eq!(AreaShare::new(0), None);
    assert_eq!(AreaShare::new(AreaShare::MOST + 1), None);
}

#[test]
fn rows_resize_and_balance_among_the_areas_windows() {
    let mut editor = editor(40, 200);
    let first = selected(&editor);
    let a = placed(&mut editor, "*web: a*");
    let b = placed(&mut editor, "*web: b*");
    editor.select_window(a);
    let before = rows(&editor, a);
    editor.resize_window(Way::Down, 4).unwrap();
    assert_eq!(rows(&editor, a), before + 4);
    assert_eq!(rows(&editor, first), 39, "the tree is untouched");
    assert!(editor.balance_windows());
    assert_eq!(rows(&editor, a).abs_diff(rows(&editor, b)), 1);
}

#[test]
fn c_x_o_reaches_the_area_but_a_window_beside_never_is_it() {
    let mut editor = editor(40, 200);
    let first = selected(&editor);
    let a = placed(&mut editor, "*web: a*");
    editor.other_window(1);
    assert_eq!(selected(&editor), a);
    editor.other_window(1);
    assert_eq!(selected(&editor), first);
    assert_eq!(editor.window_beside(|_, _| true), None);
    // From the area, the tree's window.
    editor.select_window(a);
    assert_eq!(editor.window_beside(|_, _| true), Some(first));
}

#[test]
fn a_space_switch_leaves_the_area_where_it_is() {
    let mut editor = editor(40, 200);
    let a = placed(&mut editor, "*web: a*");
    editor.select_window(a);
    let tree = editor.lone_window_tree();
    let old = editor.swap_window_tree(tree).unwrap();
    assert_eq!(editor.area_windows(), [a]);
    assert_eq!(selected(&editor), a, "stays selected");
    editor.swap_window_tree(old).unwrap();
    assert_eq!(editor.area_windows(), [a]);
}

#[test]
fn the_side_window_and_the_area_share_the_frame() {
    let mut editor = editor(40, 200);
    let first = selected(&editor);
    let list = editor.add_buffer(Buffer::from_text("list", "a\n"));
    let side = editor.show_side_window(list, 32);
    let a = placed(&mut editor, "*web: a*");
    let outer = |id| editor.regions(id).unwrap().outer();
    assert_eq!(
        outer(side).columns + outer(first).columns + outer(a).columns,
        200
    );
    assert_eq!(outer(a).columns, 80);
    assert_eq!(outer(first).column, 33);
}

/// The spaces modes' areas (ADR 0234): a switch takes the area out with what it held and puts
/// the other mode's in, hidden or not, as it was.
#[test]
fn a_mode_switch_takes_the_area_out_and_puts_it_back_as_it_was() {
    let mut editor = editor(40, 200);
    let tree = selected(&editor);
    let a = placed(&mut editor, "*web: a*");
    let b = placed(&mut editor, "*web: b*");
    editor.select_window(b);
    let away = editor.swap_area(super::BrowserArea::default());
    assert!(!editor.area_shown());
    assert_eq!(editor.frame().windows().len(), 1, "only the tree's");
    assert_eq!(selected(&editor), tree, "the selection leaves the area");
    let c = placed(&mut editor, "*web: c*");
    let other = editor.swap_area(away);
    assert_eq!(editor.area_windows(), [a, b]);
    assert_eq!(
        (shows(&editor, a), shows(&editor, b)),
        ("*web: a*", "*web: b*")
    );
    assert_eq!(selected(&editor), tree);
    // The other mode's area was shown, and comes back so.
    editor.set_area_shown(false);
    let hidden = editor.swap_area(other);
    assert_eq!(editor.area_windows(), [c]);
    editor.swap_area(hidden);
    assert!(!editor.area_shown(), "a hidden area stays hidden");
    assert!(editor.set_area_shown(true));
    assert_eq!(editor.area_windows(), [a, b]);
}

/// An area out of the frame gives its layout for a restart, as the frame's does (ADR 0253),
/// with no selection; laid out again and taken out, it gives the same.
#[test]
fn an_area_out_of_the_frame_gives_its_layout() {
    let mut editor = editor(40, 200);
    assert_eq!(super::BrowserArea::default().layout(), None, "empty");
    let a = placed(&mut editor, "*web: a*");
    let b = placed(&mut editor, "*web: b*");
    editor.select_window(b);
    let pages: Vec<BufferId> = [a, b]
        .iter()
        .map(|&id| editor.window_by_id(id).unwrap().buffer())
        .collect();
    let shown = editor.area_layout().unwrap();
    let away = editor.swap_area(super::BrowserArea::default());
    let layout = away.layout().unwrap();
    assert_eq!(layout.pages, pages);
    assert_eq!(layout.tiling, shown.tiling);
    assert_eq!((layout.selected, layout.hidden), (None, false));
    // A hidden one says so, and a restart lays it out again and takes it out as it was.
    editor.swap_area(away);
    editor.set_area_shown(false);
    let hidden = editor.swap_area(super::BrowserArea::default());
    let layout = hidden.layout().unwrap();
    assert!(layout.hidden);
    let mut again = Editor::with_buffer(Buffer::from_text("t", ""));
    again.set_frame_size(FrameSize {
        rows: 40,
        columns: 200,
    });
    let pages: Vec<BufferId> = ["*web: a*", "*web: b*"]
        .iter()
        .map(|name| page(&mut again, name))
        .collect();
    let taken = super::AreaLayout { pages, ..layout };
    assert_eq!(again.set_area_layout(&taken).len(), 2);
    let out = again.swap_area(super::BrowserArea::default());
    assert_eq!(out.layout(), Some(taken));
    assert!(!again.area_shown());
}

#[test]
fn a_page_killed_while_its_mode_was_away_leaves_the_area() {
    let mut editor = editor(40, 200);
    let a = placed(&mut editor, "*web: a*");
    let b = placed(&mut editor, "*web: b*");
    let killed = editor.window_by_id(a).unwrap().buffer();
    let away = editor.swap_area(super::BrowserArea::default());
    editor.kill_buffer(killed);
    editor.swap_area(away);
    assert_eq!(editor.area_windows(), [b]);
    let gone = editor.window_by_id(b).unwrap().buffer();
    let away = editor.swap_area(super::BrowserArea::default());
    editor.kill_buffer(gone);
    editor.swap_area(away);
    assert!(!editor.area_shown(), "an area left with no page is empty");
    let c = page(&mut editor, "*web: c*");
    assert!(matches!(editor.place_page(c), Some(Placed::New(_))));
}

/// A restart hands the area over as data (ADR 0234): its pages, rows, selection and whether it
/// was hidden.
#[test]
fn the_area_s_layout_is_handed_over_and_taken_as_it_was() {
    let mut editor = editor(40, 200);
    let tree = selected(&editor);
    let a = placed(&mut editor, "*web: a*");
    let b = placed(&mut editor, "*web: b*");
    editor.select_window(b);
    editor.resize_window(Way::Down, 4).unwrap();
    let layout = editor.area_layout().unwrap();
    assert_eq!(layout.selected, Some(1));
    assert!(!layout.hidden);
    let mut new = self::editor(40, 200);
    let pages: Vec<BufferId> = (["*web: a*", "*web: b*"].iter())
        .map(|name| page(&mut new, name))
        .collect();
    let taken = new.set_area_layout(&super::AreaLayout {
        pages,
        ..layout.clone()
    });
    assert_eq!(taken.len(), 2);
    assert_eq!(new.area_windows(), taken);
    assert_eq!(selected(&new), taken[1]);
    assert_eq!(rows(&new, taken[1]), rows(&editor, b));
    assert_eq!(rows(&new, taken[0]), rows(&editor, a));
    assert!(
        new.set_area_layout(&layout).is_empty(),
        "once, into no area"
    );
    // Hidden, it is handed over hidden, with no selection.
    editor.select_window(tree);
    editor.set_area_shown(false);
    let hidden = editor.area_layout().unwrap();
    assert!(hidden.hidden && hidden.selected.is_none());
    assert_eq!(hidden.tiling, layout.tiling);
}

#[test]
fn a_layout_with_a_buffer_that_is_no_page_s_shares_the_rows_of_the_pages_left() {
    let mut editor = editor(40, 200);
    let tree = selected(&editor);
    let a = page(&mut editor, "*web: a*");
    let notes = editor.add_buffer(Buffer::from_text("notes", ""));
    let b = page(&mut editor, "*web: b*");
    let crooked = crate::frame::Tiling::Run {
        way: Way::Down,
        children: vec![
            (5, crate::frame::Tiling::Window),
            (1, crate::frame::Tiling::Window),
            (1, crate::frame::Tiling::Window),
        ],
    };
    let taken = editor.set_area_layout(&super::AreaLayout {
        pages: vec![a, notes, b],
        tiling: crooked,
        selected: Some(2),
        hidden: false,
    });
    assert_eq!(taken.len(), 2);
    assert!(
        rows(&editor, taken[0]).abs_diff(rows(&editor, taken[1])) <= 1,
        "even"
    );
    assert_eq!(
        selected(&editor),
        tree,
        "a selection given for other windows is not taken"
    );
    let mut empty = self::editor(40, 200);
    let notes = empty.add_buffer(Buffer::from_text("notes", ""));
    let layout = super::AreaLayout {
        pages: vec![notes],
        tiling: crate::frame::Tiling::Window,
        selected: None,
        hidden: true,
    };
    assert!(empty.set_area_layout(&layout).is_empty());
    assert!(empty.area_layout().is_none());
}

#[path = "area_split_tests.rs"]
mod split;

#[test]
fn a_page_s_windows_close_and_the_page_stays() {
    let mut editor = editor(40, 200);
    let a = placed(&mut editor, "a");
    let b = placed(&mut editor, "b");
    let a_page = editor.window_by_id(a).unwrap().buffer();
    let b_page = editor.window_by_id(b).unwrap().buffer();
    assert!(editor.close_page_windows(a_page));
    assert_eq!(editor.area_windows(), [b]);
    assert!(editor.buffer(a_page).is_some(), "the page stays");
    assert!(!editor.close_page_windows(a_page), "none shows it");
    // Hidden, its kept windows close too; the last one takes the area.
    editor.set_area_shown(false);
    assert!(editor.close_page_windows(b_page));
    assert!(editor.area_layout().is_none());
}
