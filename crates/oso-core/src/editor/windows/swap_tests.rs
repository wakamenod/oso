//! The selected window trading places with the one beside it, as Emacs's
//! `windmove-swap-states-*` do (ADR 0235), and the windows it never trades with.
//!
//! Must not depend on: the host's window.

use super::NoWindow;
use super::tests::{editor, ids, lines, selected};
use crate::buffer::{Buffer, BufferId};
use crate::editor::Editor;
use crate::frame::{CellRect, Side, Way};
use crate::selection::SelectionSet;
use crate::window::{DockSlot, RowMap, WindowId};

const LINE: usize = "line 000\n".len();

fn outer(editor: &Editor, id: WindowId) -> CellRect {
    editor.regions(id).unwrap().outer()
}

fn shows(editor: &Editor, id: WindowId) -> BufferId {
    editor.window_by_id(id).unwrap().buffer()
}

#[test]
fn the_windows_trade_places_the_places_keep_their_sizes_and_the_selection_goes_along() {
    let mut editor = editor(&lines(100), (40, 81));
    let a = selected(&editor);
    let shown = shows(&editor, a);
    let other = editor.add_buffer(Buffer::from_text("other", &lines(10)));
    let b = editor.split_window(Way::Across, false).unwrap();
    editor.show_in(b, other);
    editor.resize_window(Way::Across, 10).unwrap();
    editor.current_mut().0.selections = SelectionSet::new(LINE * 70);
    editor.follow_cursor();
    let scroll = editor.window().scroll();
    let width = editor.window().size().columns;
    let (left, right) = (outer(&editor, a), outer(&editor, b));
    assert_ne!(left.columns, right.columns, "places of their own sizes");

    assert_eq!(editor.windmove_swap_states(Side::Right), Ok(()));
    assert_eq!(ids(&editor), [b, a], "they traded places");
    assert_eq!(selected(&editor), a, "the selection went with its buffer");
    assert_eq!((outer(&editor, b), outer(&editor, a)), (left, right));
    let window = editor.window();
    assert_eq!(window.buffer(), shown);
    assert_eq!(window.selections.primary().cursor, LINE * 70);
    assert_eq!(window.scroll().start, scroll.start, "the view went too");
    let text = editor.regions(a).unwrap().text.columns;
    assert_ne!(window.size().columns, width);
    assert_eq!(window.size().columns, text, "laid out at its new width");
    assert_eq!(shows(&editor, b), other);

    assert_eq!(editor.windmove_swap_states(Side::Left), Ok(()));
    assert_eq!(ids(&editor), [a, b], "and back");
    assert_eq!((outer(&editor, a), outer(&editor, b)), (left, right));
    assert_eq!(selected(&editor), a);
}

#[test]
fn with_no_window_that_way_it_says_so_as_windmove_does() {
    let mut editor = editor(&lines(30), (40, 81));
    let a = selected(&editor);
    assert_eq!(
        editor.windmove_swap_states(Side::Left),
        Err(NoWindow(Side::Left))
    );
    let b = editor.split_window(Way::Down, false).unwrap();
    assert_eq!(
        editor.windmove_swap_states(Side::Up),
        Err(NoWindow(Side::Up))
    );
    assert_eq!(editor.windmove_swap_states(Side::Down), Ok(()));
    assert_eq!(ids(&editor), [b, a]);
    assert_eq!(selected(&editor), a);
}

#[test]
fn the_side_window_never_trades_places() {
    let mut editor = editor(&lines(30), (40, 120));
    let tree = selected(&editor);
    let list = editor.add_buffer(Buffer::from_text("*Spaces*", "s\n"));
    let side = editor.show_side_window(list, 30);
    assert_eq!(editor.window_toward(Side::Left), Ok(side));
    assert_eq!(
        editor.windmove_swap_states(Side::Left),
        Err(NoWindow(Side::Left))
    );
    editor.select_window(side);
    assert_eq!(editor.window_toward(Side::Right), Ok(tree));
    assert_eq!(
        editor.windmove_swap_states(Side::Right),
        Err(NoWindow(Side::Right))
    );
    assert_eq!(
        (editor.side_window(), ids(&editor)),
        (Some(side), vec![tree])
    );
}

#[test]
fn a_docked_window_and_its_host_never_trade_places_with_each_other() {
    let mut editor = Editor::with_buffer(Buffer::from_text("*claude: s*", "one\ntwo\n"));
    editor.set_frame_size(crate::frame::FrameSize {
        rows: 30,
        columns: 80,
    });
    let host = editor.window().buffer();
    let input = editor.add_buffer(Buffer::from_text("*compose: s*", ""));
    editor.set_dock(host, DockSlot::Composer, Some(input));
    let composer = editor.dock_window(host, DockSlot::Composer).unwrap();
    for part in [selected(&editor), composer] {
        editor.select_window(part);
        for side in [Side::Up, Side::Down, Side::Left, Side::Right] {
            assert_eq!(editor.windmove_swap_states(side), Err(NoWindow(side)));
        }
        assert_eq!(selected(&editor), part);
    }
}

#[test]
fn a_hosts_docks_go_with_it() {
    let mut editor = Editor::with_buffer(Buffer::from_text("*claude: s*", "one\ntwo\n"));
    editor.set_frame_size(crate::frame::FrameSize {
        rows: 30,
        columns: 120,
    });
    let a = selected(&editor);
    let host = editor.window().buffer();
    let input = editor.add_buffer(Buffer::from_text("*compose: s*", ""));
    editor.set_dock(host, DockSlot::Composer, Some(input));
    let composer = editor.dock_window(host, DockSlot::Composer).unwrap();
    let b = editor.split_window(Way::Across, false).unwrap();
    let file = editor.add_buffer(Buffer::from_text("f", "f\n"));
    editor.show_in(b, file);
    let column = |editor: &Editor| outer(editor, composer).column;
    assert_eq!(column(&editor), outer(&editor, a).column);
    assert_eq!(editor.windmove_swap_states(Side::Right), Ok(()));
    assert_eq!(column(&editor), outer(&editor, a).column, "under its host");
    assert_ne!(column(&editor), outer(&editor, b).column);
    // From the composer too: the whole session goes, and point stays in the composer.
    let place = outer(&editor, a);
    editor.select_window(composer);
    assert_eq!(editor.windmove_swap_states(Side::Left), Ok(()));
    assert_eq!(outer(&editor, b), place, "the file has the session's place");
    assert_eq!(column(&editor), outer(&editor, a).column);
    assert_eq!(selected(&editor), composer);
    assert_eq!(
        editor.windmove_swap_states(Side::Left),
        Err(NoWindow(Side::Left))
    );
}

#[test]
fn the_browser_areas_windows_never_trade_places_with_the_trees() {
    let mut editor = editor(&lines(30), (40, 160));
    let tree = selected(&editor);
    let page = editor.add_buffer(Buffer::page("page"));
    let area = editor.place_page(page).expect("a page").window();
    editor.select_window(tree);
    assert_eq!(editor.window_toward(Side::Right), Ok(area));
    assert_eq!(
        editor.windmove_swap_states(Side::Right),
        Err(NoWindow(Side::Right))
    );
    editor.select_window(area);
    assert_eq!(editor.window_toward(Side::Left), Ok(tree));
    assert_eq!(
        editor.windmove_swap_states(Side::Left),
        Err(NoWindow(Side::Left))
    );
    assert!(editor.in_area(area));
    assert_eq!(ids(&editor), [tree]);
}

#[test]
fn two_of_the_browser_areas_windows_trade_places_in_it() {
    let mut editor = editor(&lines(30), (40, 160));
    let tree = selected(&editor);
    let one = editor.add_buffer(Buffer::page("one"));
    let two = editor.add_buffer(Buffer::page("two"));
    let a = editor.place_page(one).expect("a page").window();
    let b = editor.place_page(two).expect("a page").window();
    editor.select_window(a);
    let (top, bottom) = (outer(&editor, a), outer(&editor, b));
    assert_eq!(editor.window_toward(Side::Down), Ok(b));
    assert_eq!(editor.windmove_swap_states(Side::Down), Ok(()));
    assert_eq!(selected(&editor), a, "the selection goes along");
    assert_eq!(outer(&editor, a), bottom);
    assert_eq!(outer(&editor, b), top);
    assert_eq!(shows(&editor, a), one);
    assert_eq!(editor.area_windows(), [b, a]);
    assert_eq!(ids(&editor), [tree], "the tree is untouched");
}

#[test]
fn a_pairs_windows_never_trade_places_not_even_with_each_other() {
    let mut editor = editor(&lines(30), (40, 120));
    let a = selected(&editor);
    let other = editor.add_buffer(Buffer::from_text("old", &lines(30)));
    let pair = editor
        .pair_window(Way::Across, other, RowMap::same())
        .unwrap();
    editor.select_window(a);
    let c = editor.split_window(Way::Down, false).unwrap();
    // a | pair
    //    c, a split of a pair's window going below the whole pair
    assert_eq!(editor.window_toward(Side::Right), Ok(pair));
    assert_eq!(
        editor.windmove_swap_states(Side::Right),
        Err(NoWindow(Side::Right))
    );
    editor.select_window(c);
    assert_eq!(editor.window_toward(Side::Up), Ok(a));
    assert_eq!(
        editor.windmove_swap_states(Side::Up),
        Err(NoWindow(Side::Up)),
        "nor with another window"
    );
    editor.select_window(pair);
    assert_eq!(editor.window_toward(Side::Left), Ok(a));
    assert_eq!(
        editor.windmove_swap_states(Side::Left),
        Err(NoWindow(Side::Left))
    );
    assert_eq!(ids(&editor), [a, pair, c]);
}
