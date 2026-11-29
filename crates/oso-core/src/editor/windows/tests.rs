//! Splitting, deleting, selecting and resizing the tiled windows on the editor (ADR 0112).
//! What each window keeps of its own over a shared buffer is in `buffer_tests`.
//!
//! Must not depend on: the host's window.

use std::path::PathBuf;

use super::*;
use crate::buffer::Buffer;
use crate::editor::{Status, VisualAids};
use crate::frame::{FrameSize, Side, Way};
use crate::selection::{MarkActive, Selection, SelectionSet};
use crate::window::{Screen, Scroll};

pub(super) fn lines(n: usize) -> String {
    (0..n).map(|i| format!("line {i:03}\n")).collect()
}

/// An editor on `text` in a frame of `rows` by `columns`.
pub(super) fn editor(text: &str, (rows, columns): (usize, usize)) -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", text));
    editor.set_frame_size(FrameSize { rows, columns });
    editor
}

pub(super) fn ids(editor: &Editor) -> Vec<WindowId> {
    editor.splits.iter().collect()
}

pub(super) fn selected(editor: &Editor) -> WindowId {
    editor.window().id()
}

pub(super) fn status(editor: &Editor, id: WindowId) -> Status {
    let mut status = Status::default();
    editor.status_into(id, &mut status);
    status
}

pub(super) fn screen(editor: &Editor, id: WindowId) -> Screen {
    let mut screen = Screen::default();
    editor.screen_of(id, &mut screen);
    screen
}

#[test]
fn a_split_below_keeps_the_original_selected_and_shares_its_rows() {
    let mut editor = editor(&lines(100), (24, 80));
    let first = selected(&editor);
    let new = editor.split_window(Way::Down, false).unwrap();
    assert_ne!(new, first);
    assert_eq!(ids(&editor), [first, new]);
    assert_eq!(selected(&editor), first, "the original stays selected");
    let (top, bottom) = (
        *editor.regions(first).unwrap(),
        *editor.regions(new).unwrap(),
    );
    // 23 rows above the echo area: 12 and 11, each with its modeline.
    assert_eq!((top.text.rows, bottom.text.rows), (11, 10));
    assert_eq!(bottom.outer().row, top.outer().row + top.outer().rows);
    assert_eq!(editor.window().size().rows, 11, "its own text area");
    assert_eq!(editor.window_by_id(new).unwrap().size().rows, 10);
    assert_eq!(editor.windows().len(), 2);
}

#[test]
fn a_split_right_puts_a_divider_on_the_left_window_and_can_select_the_new_one() {
    let mut editor = editor(&lines(10), (24, 81));
    let first = selected(&editor);
    let new = editor.split_window(Way::Across, true).unwrap();
    assert_eq!(selected(&editor), new, "…-and-select");
    let (left, right) = (
        *editor.regions(first).unwrap(),
        *editor.regions(new).unwrap(),
    );
    assert!(left.divider.is_some() && right.divider.is_none());
    assert_eq!(left.text.columns + 1 + right.text.columns, 81);
    assert_eq!(right.text.column, left.outer().columns);
}

#[test]
fn the_new_window_has_the_primary_cursor_its_mark_ring_region_and_view_but_no_other_cursors() {
    let mut editor = editor(&lines(100), (41, 80));
    let row = "line 000\n".len();
    let cursors = vec![Selection::at(row * 30), Selection::at(row * 40 + 2)];
    let mut set = SelectionSet::from_parts(cursors, 1).unwrap();
    set.push_primary_mark(row * 35);
    set.push_marks();
    set.set_mark_active(MarkActive::Active);
    editor.current_mut().0.selections = set.clone();
    editor.follow_cursor();
    let scroll = editor.window().scroll();
    let new = editor.split_window(Way::Down, false).unwrap();
    let window = editor.window_by_id(new).unwrap();
    assert_eq!(window.buffer(), editor.window().buffer());
    assert_eq!(window.selections.len(), 1);
    assert_eq!(window.selections.primary(), set.primary());
    assert_eq!(window.selections.mark_ring(), set.mark_ring());
    assert!(window.selections.mark_active().is_active());
    // Halves of the same height follow the cursor alike.
    assert_eq!(window.scroll(), editor.window().scroll(), "the same view");
    assert_ne!(scroll, Scroll::default());
    assert_eq!(
        editor.window().selections.len(),
        2,
        "the original keeps its own"
    );
}

#[test]
fn a_split_too_small_is_refused_and_changes_nothing() {
    // 6 rows above the echo area: halves of 3 and 3 keep 2 text rows each, but 5 do not.
    let mut editor = editor(&lines(10), (7, 80));
    assert!(editor.split_window(Way::Down, false).is_ok());
    let before = ids(&editor);
    assert_eq!(editor.split_window(Way::Down, false), Err(TooSmall));
    assert_eq!(ids(&editor), before);
    assert_eq!(editor.windows().len(), 2);
    // 21 columns: 11 and 10 with the divider leave 10 and 10 text columns, but 20 do not.
    let mut editor = editor_on(20);
    assert_eq!(editor.split_window(Way::Across, false), Err(TooSmall));
    let mut editor = editor_on(21);
    assert!(editor.split_window(Way::Across, false).is_ok());
}

#[test]
fn a_split_below_the_frame_spans_its_width_takes_its_share_and_is_selected() {
    use crate::frame::Percent;
    let mut editor = editor(&lines(100), (41, 80));
    let first = selected(&editor);
    let right = editor.split_window(Way::Across, false).unwrap();
    let new = editor.split_frame_below(Percent::new(30)).unwrap();
    assert_eq!(ids(&editor), [first, right, new]);
    assert_eq!(selected(&editor), new);
    let below = editor.regions(new).unwrap().outer();
    // 40 rows above the echo area: 12 of them, the whole width.
    assert_eq!(
        (below.row, below.rows, below.column, below.columns),
        (28, 12, 0, 80)
    );
    assert_eq!(editor.regions(first).unwrap().outer().rows, 28);
    assert_eq!(editor.regions(right).unwrap().outer().rows, 28);
    // Too few rows: nothing changes.
    let mut editor = editor_on(80);
    editor.set_frame_size(FrameSize {
        rows: 6,
        columns: 80,
    });
    let before = ids(&editor);
    assert_eq!(editor.split_frame_below(Percent::new(30)), Err(TooSmall));
    assert_eq!(ids(&editor), before);
}

fn editor_on(columns: usize) -> Editor {
    editor("text", (24, columns))
}

#[test]
fn deleting_selects_the_window_selected_most_recently_before_it() {
    let mut editor = editor(&lines(10), (40, 80));
    let a = selected(&editor);
    let b = editor.split_window(Way::Down, false).unwrap();
    let c = editor.split_window(Way::Down, false).unwrap();
    editor.select_window(c);
    editor.select_window(b);
    assert_eq!(editor.delete_window(), Ok(()));
    assert_eq!(selected(&editor), c, "c was selected before b");
    assert_eq!(ids(&editor), [a, c]);
    assert!(editor.window_by_id(b).is_none());
    assert_eq!(editor.delete_window(), Ok(()));
    assert_eq!(selected(&editor), a);
    assert_eq!(editor.delete_window(), Err(SoleWindow));
    assert_eq!(SoleWindow.to_string(), "Attempt to delete the sole window");
    assert_eq!(
        editor.regions(a).unwrap().text.rows,
        38,
        "the whole tiled area"
    );
}

#[test]
fn deleting_the_other_windows_leaves_the_selected_one_alone_and_the_sole_one_as_it_is() {
    let mut editor = editor(&lines(10), (40, 80));
    let a = selected(&editor);
    let b = editor.split_window(Way::Across, false).unwrap();
    editor.split_window(Way::Down, false).unwrap();
    editor.select_window(b);
    editor.delete_other_windows();
    assert_eq!(ids(&editor), [b]);
    assert_eq!(editor.windows().len(), 1);
    assert!(editor.window_by_id(a).is_none());
    assert_eq!(editor.regions(b).unwrap().text.columns, 80);
    let before = editor.frame().clone();
    editor.delete_other_windows();
    assert_eq!(*editor.frame(), before);
}

#[test]
fn other_window_goes_in_the_trees_order_and_wraps_around_both_ways() {
    let mut editor = editor(&lines(10), (40, 80));
    let a = selected(&editor);
    let c = editor.split_window(Way::Down, false).unwrap();
    // The new window goes right after the one split, before `c`.
    let b = editor.split_window(Way::Across, false).unwrap();
    assert_eq!(ids(&editor), [a, b, c]);
    editor.other_window(1);
    assert_eq!(selected(&editor), b);
    editor.other_window(2);
    assert_eq!(selected(&editor), a, "around the end");
    editor.other_window(-1);
    assert_eq!(selected(&editor), c, "back past the start");
    editor.other_window(0);
    assert_eq!(selected(&editor), c);
    editor.other_window(isize::MIN);
    editor.other_window(isize::MAX);
    assert!(ids(&editor).contains(&selected(&editor)));
}

#[test]
fn other_window_skips_a_window_the_frame_has_no_room_for() {
    let mut editor = editor(&lines(10), (12, 80));
    let a = selected(&editor);
    let b = editor.split_window(Way::Down, false).unwrap();
    let c = editor.split_window(Way::Down, false).unwrap();
    assert_eq!(ids(&editor), [a, c, b]);
    // 4 rows above the echo area hold two windows of a text row and a modeline.
    editor.set_frame_size(FrameSize {
        rows: 5,
        columns: 80,
    });
    assert_eq!(
        editor.regions(b).unwrap().outer().rows,
        0,
        "the last goes first"
    );
    editor.other_window(1);
    assert_eq!(selected(&editor), c);
    editor.other_window(1);
    assert_eq!(selected(&editor), a, "past b");
    // Selected anyway, it takes the cells of another.
    editor.select_window(b);
    assert_eq!(selected(&editor), b);
    assert!(editor.regions(b).unwrap().outer().rows > 0);
}

#[test]
fn windmove_selects_the_window_on_that_side_at_the_cursors_row_or_column() {
    let mut editor = editor(&lines(30), (40, 81));
    let a = selected(&editor);
    let b = editor.split_window(Way::Across, false).unwrap();
    editor.select_window(b);
    let c = editor.split_window(Way::Down, false).unwrap();
    // a | b
    //   | c
    assert_eq!(editor.windmove(Side::Right), Err(NoWindow(Side::Right)));
    assert_eq!(
        NoWindow(Side::Right).to_string(),
        "No window right from selected window"
    );
    assert_eq!(editor.windmove(Side::Down), Ok(()));
    assert_eq!(selected(&editor), c);
    assert_eq!(editor.windmove(Side::Up), Ok(()));
    assert_eq!(selected(&editor), b);
    assert_eq!(editor.windmove(Side::Left), Ok(()));
    assert_eq!(selected(&editor), a);
    // From the bottom of `a`, its cursor's row is beside `c`.
    let row = "line 000\n".len();
    editor.current_mut().0.selections = SelectionSet::new(row * 25);
    editor.follow_cursor();
    assert_eq!(editor.windmove(Side::Right), Ok(()));
    assert_eq!(selected(&editor), c);
    assert_eq!(editor.windmove(Side::Down), Err(NoWindow(Side::Down)));
    assert_eq!(
        NoWindow(Side::Up).to_string(),
        "No window up from selected window"
    );
}

#[test]
fn resizing_takes_cells_from_the_neighbours_and_says_when_nothing_moved() {
    let mut editor = editor(&lines(30), (40, 80));
    let a = selected(&editor);
    let b = editor.split_window(Way::Down, false).unwrap();
    let rows = |editor: &Editor, id| editor.regions(id).unwrap().text.rows;
    let (before_a, before_b) = (rows(&editor, a), rows(&editor, b));
    assert_eq!(editor.resize_window(Way::Down, 3), Ok(()));
    assert_eq!(rows(&editor, a), before_a + 3);
    assert_eq!(rows(&editor, b), before_b - 3);
    assert_eq!(
        editor.window().size().rows,
        before_a + 3,
        "the view's size too"
    );
    assert_eq!(editor.resize_window(Way::Down, -5), Ok(()));
    assert_eq!(rows(&editor, a), before_a - 2);
    assert_eq!(editor.resize_window(Way::Down, 0), Ok(()));
    assert_eq!(
        editor.resize_window(Way::Across, 1),
        Err(CannotResize::Enlarge),
        "nothing beside it"
    );
    assert_eq!(
        editor.resize_window(Way::Across, -1),
        Err(CannotResize::Shrink)
    );
    assert_eq!(
        CannotResize::Enlarge.to_string(),
        "Cannot enlarge the window"
    );
    assert_eq!(CannotResize::Shrink.to_string(), "Cannot shrink the window");
    // As far as the other keeps the smallest a window may be, and no further.
    assert_eq!(editor.resize_window(Way::Down, isize::MAX), Ok(()));
    assert_eq!(rows(&editor, b), 2);
    assert_eq!(
        editor.resize_window(Way::Down, 1),
        Err(CannotResize::Enlarge)
    );
    assert!(editor.balance_windows());
    assert_eq!(rows(&editor, a).abs_diff(rows(&editor, b)), 1);
    assert!(!editor.balance_windows(), "already balanced");
}

#[test]
fn selecting_another_window_flashes_and_a_delete_is_not_mistaken_for_it() {
    let mut editor = editor("text", (24, 80));
    let other = editor.split_window(Way::Down, false).unwrap();
    let before = editor.view_sample();
    editor.select_window(other);
    assert!(editor.flashes(&before, &editor.view_sample()));
    // Deleting it selects the first again, which is another window than `other`.
    let before = editor.view_sample();
    editor.delete_window().unwrap();
    assert!(editor.flashes(&before, &editor.view_sample()));
}

#[test]
fn window_commands_inside_a_prompt_keep_the_window_beneath_by_its_name() {
    let mut editor = editor("text", (24, 80));
    let first = selected(&editor);
    let other = editor.split_window(Way::Down, false).unwrap();
    editor.select_window(other);
    editor
        .open_prompt("Name: ", crate::minibuffer::Kind::Text { history: None })
        .unwrap();
    assert_eq!(editor.tiled().0.id(), other);
    editor.quit();
    assert_eq!(selected(&editor), other);
    assert!(editor.window_by_id(first).is_some());
}

#[test]
fn enlarging_stops_where_a_neighbours_line_count_cannot_be_read_from() {
    // The neighbour shows a buffer that may hold secrets, of 3 lines or of 100,000, whose
    // gutters are 4 and 7 columns wide.
    let stop = |lines: usize| {
        let mut editor = editor("text", (24, 61));
        editor.set_visual_aids(VisualAids {
            line_numbers: true,
            ..VisualAids::default()
        });
        let mut secret = Buffer::visiting(PathBuf::from("/a/.env"));
        secret.apply_load(crate::load::decode_all(
            "x\n".repeat(lines).as_bytes(),
            crate::display_map::TabWidth::default(),
        ));
        let secret = editor.add_buffer(secret);
        let me = selected(&editor);
        let other = editor.split_window(Way::Across, true).unwrap();
        editor.show(secret);
        assert!(editor.set_wraps(secret, true));
        editor.select_window(me);
        editor.resize_window(Way::Across, isize::MAX).unwrap();
        // A window that narrow wraps nothing, and still shows its cursor's row.
        editor.select_window(other);
        editor.follow_cursor();
        let wrapped = editor.window().wrap().is_some_and(|wrap| wrap.wraps());
        assert_eq!(
            wrapped,
            lines < 1000,
            "7 columns are below the narrowest wrap"
        );
        assert!(!screen(&editor, other).rows().is_empty());
        let regions = *editor.regions(other).unwrap();
        (regions.area().columns, regions.text.columns)
    };
    let (few, many) = (stop(3), stop(100_000));
    assert_eq!(few.0, many.0, "the same stop");
    assert_eq!(
        (few.1, many.1),
        (10, 7),
        "fewer text columns beside a wider gutter"
    );
}

#[test]
fn a_deleted_window_gives_its_cells_to_the_one_before_it_or_after_the_first() {
    let mut editor = editor(&lines(10), (40, 80));
    let a = selected(&editor);
    let c = editor.split_window(Way::Down, false).unwrap();
    let b = editor.split_window(Way::Down, false).unwrap();
    assert_eq!(ids(&editor), [a, b, c]);
    let rows = |editor: &Editor, id| editor.regions(id).unwrap().outer().rows;
    let (a_rows, b_rows, c_rows) = (rows(&editor, a), rows(&editor, b), rows(&editor, c));
    editor.select_window(b);
    editor.delete_window().unwrap();
    assert_eq!(rows(&editor, a), a_rows + b_rows, "the one before");
    assert_eq!(rows(&editor, c), c_rows);
    editor.select_window(a);
    editor.delete_window().unwrap();
    assert_eq!(rows(&editor, c), 39, "after the first: all of it");
}

#[test]
fn a_tiling_taken_from_one_editor_lays_another_out_the_same() {
    let mut editor = editor(&lines(10), (40, 81));
    editor.split_window(Way::Across, false).unwrap();
    editor.split_window(Way::Down, true).unwrap();
    editor.resize_window(Way::Down, 4).unwrap();
    let tiling = editor.tiling();
    assert_eq!(tiling.windows(), 3);

    let mut other = super::super::Editor::with_buffer(Buffer::from_text("t", &lines(10)));
    other.set_frame_size(FrameSize {
        rows: 40,
        columns: 81,
    });
    let ids = other.set_tiling(&tiling).unwrap();
    assert_eq!(ids.len(), 3);
    assert_eq!(ids[0], other.window().id(), "the window it had comes first");
    assert_eq!(other.tiling(), tiling);
    let cells = |editor: &Editor| -> Vec<_> {
        editor
            .frame()
            .windows()
            .iter()
            .map(|(_, regions)| *regions)
            .collect()
    };
    assert_eq!(cells(&other), cells(&editor), "the same cells");
    let buffer = other.window().buffer();
    assert!(other.windows().all(|window| window.buffer() == buffer));
    assert_eq!(
        other.set_tiling(&tiling),
        Err(crate::frame::BadTiling::Split),
        "only from one window"
    );
}

#[test]
fn a_tiling_waits_for_the_prompts_to_close() {
    let mut editor = editor("text", (24, 80));
    let tiling = crate::frame::Tiling::Run {
        way: Way::Down,
        children: vec![
            (1, crate::frame::Tiling::Window),
            (1, crate::frame::Tiling::Window),
        ],
    };
    editor.ask("Exit?", "keyboard-quit").unwrap();
    assert_eq!(
        editor.set_tiling(&tiling),
        Err(crate::frame::BadTiling::Split)
    );
    editor.quit();
    assert_eq!(editor.set_tiling(&tiling).map(|ids| ids.len()), Ok(2));
}
