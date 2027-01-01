//! Tests of the tables that windows show (ADR 0384, step 3): what is lined up, and that search, the region,
//! clicks, copying and the cursor go by the text and never by the padding.
//!
//! Must not depend on: `command` or `keymap`.

use super::*;
use crate::buffer::{Buffer, Mode, Replacement};
use crate::editor::MatchCells;
use crate::editor::edit_tests::{plain_edit, set_at};
use crate::frame::{CellRect, FrameSize, Way};
use crate::kill::Direction;
use crate::selection::{MarkActive, Selection, SelectionSet};
use crate::window::ViewSize;

/// `商品    │ 数`, `紅茶    │ 12`, `ほうじ茶│  3`.
const TEA: &str = "商品,数\n紅茶,12\nほうじ茶,3\n";
const COLUMN: usize = 8;

fn editor(text: &str) -> Editor {
    let mut buffer = Buffer::from_text("a.csv", text);
    assert!(buffer.set_mode(Mode::Csv));
    let mut editor = Editor::with_buffer(buffer);
    editor.set_view_size(ViewSize::new(6, 60));
    editor.line_up_tables();
    editor
}

fn cell(row: usize, column: usize, columns: usize) -> CellRect {
    CellRect {
        row,
        column,
        rows: 1,
        columns,
    }
}

fn cursor(editor: &Editor) -> usize {
    editor.window().selections.primary().cursor
}

fn shown_at(editor: &Editor) -> (usize, usize) {
    let (window, buffer) = editor.current();
    let point = window.cursor_point(&buffer.drawn());
    (point.row, point.column)
}

/// A table with three long fields, and how the line `row` of it is drawn.
fn long_table() -> (Editor, String) {
    let long = |c: &str| c.repeat(70);
    let text = format!(
        "name,n\n{},1\n{},2\nshort,3\n{},4\n",
        long("x"),
        long("y"),
        long("z")
    );
    (editor(&text), text)
}

fn is_open(editor: &mut Editor, row: usize) -> bool {
    editor.line_up_tables();
    let display = editor.current().1.drawn();
    let cells = display.row_cells(row);
    assert!(cells == 42 || cells == 72, "{cells}");
    cells == 72
}

fn put_cursor(editor: &mut Editor, at: usize) {
    editor.current_mut().0.selections = SelectionSet::new(at);
    editor.follow_cursor();
}

#[test]
fn a_cut_field_opens_by_the_command_and_closes_by_it_or_as_the_cursor_leaves() {
    let (mut editor, text) = long_table();
    let (x, y, short) = (
        text.find('x').unwrap(),
        text.find('y').unwrap(),
        text.find("short").unwrap(),
    );
    // A cursor alone opens none, and past the cut it shows there.
    put_cursor(&mut editor, x + 60);
    assert!(!is_open(&mut editor, 1));
    assert_eq!(shown_at(&editor), (1, 39));
    assert!(editor.toggle_field());
    assert!(is_open(&mut editor, 1));
    assert_eq!(shown_at(&editor), (1, 60));
    // Anywhere in the field, its end too.
    for at in [x, x + 70] {
        put_cursor(&mut editor, at);
        assert!(is_open(&mut editor, 1), "{at}");
    }
    assert!(editor.toggle_field());
    assert!(!is_open(&mut editor, 1));
    assert!(editor.toggle_field());
    put_cursor(&mut editor, y);
    assert!(!is_open(&mut editor, 1) && !is_open(&mut editor, 2));
    put_cursor(&mut editor, x);
    assert!(!is_open(&mut editor, 1), "it does not open again by itself");
    // None at a short field, or with two cursors.
    put_cursor(&mut editor, short);
    assert!(!editor.toggle_field());
    let two = vec![Selection::at(x), Selection::at(y)];
    editor.current_mut().0.selections = SelectionSet::from_parts(two, 0).unwrap();
    assert!(!editor.toggle_field());
}

#[test]
fn what_is_written_in_a_cut_field_opens_it_and_what_is_written_elsewhere_does_not() {
    let (mut editor, text) = long_table();
    let (x, y) = (text.find('x').unwrap(), text.find('y').unwrap());
    put_cursor(&mut editor, y + 50);
    let id = editor.window().buffer();
    let write = |editor: &mut Editor, at: usize, text: &str| {
        plain_edit(editor, id, at..at, text);
        editor.follow_cursor();
    };
    write(&mut editor, x + 3, "a");
    assert!(!is_open(&mut editor, 1) && !is_open(&mut editor, 2));
    write(&mut editor, y + 51, "b");
    assert!(!is_open(&mut editor, 1));
    editor.line_up_tables();
    assert_eq!(editor.current().1.drawn().row_cells(2), 73);
    // And it stays open as what is before it is written.
    write(&mut editor, 1, "name");
    write(&mut editor, x + 9, "\n");
    editor.line_up_tables();
    assert_eq!(editor.current().1.drawn().row_cells(3), 73);
}

#[test]
fn a_search_opens_the_field_that_hides_what_it_found() {
    let hidden = format!("{}needle", "x".repeat(60));
    let text = format!("name,n\nneedle {hidden},1\n{hidden},2\n");
    let mut editor = editor(&text);
    editor.isearch_begin(false, false);
    editor.isearch_add("needle");
    editor.follow_cursor();
    let cells = |editor: &Editor, row| editor.current().1.drawn().row_cells(row);
    assert_eq!(cells(&editor, 1), 42, "it is in what shows");
    editor.isearch_repeat(false);
    editor.follow_cursor();
    assert_eq!(cells(&editor, 1), 75);
    editor.isearch_repeat(false);
    editor.follow_cursor();
    assert_eq!((cells(&editor, 1), cells(&editor, 2)), (42, 68));
    editor.isearch_exit();
    editor.follow_cursor();
    assert_eq!(cells(&editor, 2), 68);
}

/// Up and down the table, a cursor keeps to its column, and in what is hidden to its place there.
#[test]
fn going_down_keeps_the_place_past_a_cut() {
    let (mut editor, text) = long_table();
    let [x, y, short, z] = ["x", "y", "short", "z"].map(|it| text.find(it).unwrap());
    for open in [false, true] {
        put_cursor(&mut editor, x + 60);
        if open {
            assert!(editor.toggle_field());
            editor.follow_cursor();
        }
        let mut go = |n: isize| {
            let shown = editor.table_to_move_in(n).unwrap();
            let selections = &mut editor.current_mut().0.selections;
            let _ = selections.update(|s| crate::motion::move_lines(&shown, s, n, [1, 1]));
            editor.follow_cursor();
            assert!(!is_open(&mut editor, 1) && !is_open(&mut editor, 2));
            cursor(&editor)
        };
        let places = [1, 1, 1, -1, -1, -1].map(&mut go);
        let end = short + "short".len();
        assert_eq!(places, [y + 60, end, z + 60, end, y + 60, x + 60], "{open}");
    }
}

/// A field that is cut: what reads the text has all of it, and its `…` is marked for what it hides.
#[test]
fn what_is_hidden_is_found_marked_and_copied() {
    let long = format!("{}needle{}", "x".repeat(60), "y".repeat(10));
    let text = format!("name,n\nneedle,1\n{long},2\n");
    let mut editor = editor(&text);
    let mut cells = MatchCells::default();
    editor.isearch_begin(false, false);
    editor.isearch_add("needle");
    let id = editor.tiled().0.id();
    editor.isearch_cells(id, &editor.screen_now(), &mut cells);
    assert_eq!(cells.current, [cell(1, 0, 6)]);
    assert_eq!(cells.others, [cell(2, 39, 1)], "the cut's one cell");
    // Going on to it, the cursor is there.
    editor.isearch_repeat(false);
    assert_eq!(cursor(&editor), text.rfind("needle").unwrap() + 6);
    editor.isearch_exit();
    // A region that ends in what is hidden covers the cut, and its text is all copied.
    let start = text.find(&long).unwrap();
    editor.current_mut().0.selections = SelectionSet::new(0);
    editor.line_up_tables();
    let selection = Selection {
        mark: Some(start + 62),
        ..Selection::at(0)
    };
    let selections = &mut editor.current_mut().0.selections;
    *selections = SelectionSet::from_parts(vec![selection], 0).unwrap();
    selections.set_mark_active(MarkActive::Active);
    let mut region = Vec::new();
    editor.region_cells(id, &editor.screen_now(), &mut region);
    assert_eq!(region.last(), Some(&cell(2, 0, 40)));
    let field = start..start + long.len();
    (editor.kill(std::iter::once(field), Direction::Forward, true)).unwrap();
    let copied = editor.kill_ring().get(0).unwrap().joined();
    assert_eq!(copied.to_string(), long);
}

#[test]
fn a_search_finds_the_text_and_marks_it_where_it_shows() {
    let mut editor = editor(TEA);
    editor.isearch_begin(false, false);
    editor.isearch_add("12");
    assert_eq!(cursor(&editor), TEA.find("12").unwrap() + 2);
    let mut cells = MatchCells::default();
    editor.isearch_cells(editor.tiled().0.id(), &editor.screen_now(), &mut cells);
    assert_eq!(cells.current, [cell(1, COLUMN + 1, 2)]);
    // No blank of the padding is found.
    editor.isearch_exit();
    editor.current_mut().0.selections = SelectionSet::new(0);
    editor.isearch_begin(false, false);
    editor.isearch_add(" ");
    assert_eq!(cursor(&editor), 0);
}

#[test]
fn a_region_and_what_is_copied_of_it_are_the_text() {
    let mut editor = editor(TEA);
    let start = TEA.find("紅茶").unwrap();
    let end = TEA.find("12").unwrap();
    let selection = Selection {
        mark: Some(start),
        ..Selection::at(end)
    };
    let selections = &mut editor.current_mut().0.selections;
    *selections = SelectionSet::from_parts(vec![selection], 0).unwrap();
    selections.set_mark_active(MarkActive::Active);
    let mut cells = Vec::new();
    editor.region_cells(editor.tiled().0.id(), &editor.screen_now(), &mut cells);
    // To the line between the columns, over the blanks it goes past.
    assert_eq!(cells, [cell(1, 0, COLUMN + 1)]);
    editor
        .kill(std::iter::once(start..end), Direction::Forward, true)
        .unwrap();
    let copied = editor.kill_ring().get(0).unwrap().joined();
    assert_eq!(copied.to_string(), "紅茶,");
}

#[test]
fn a_click_goes_to_the_text_under_it_and_on_blanks_to_the_end_of_the_field() {
    let mut editor = editor(TEA);
    let id = editor.tiled().0.id();
    let places = [
        // On the `2` of `12`, and on the blanks after `紅茶`, and on those before `3`.
        ((1, COLUMN + 2), TEA.find("12").unwrap() + 1),
        ((1, 6), TEA.find(",12").unwrap()),
        ((2, COLUMN + 1), TEA.find("3\n").unwrap()),
    ];
    for ((row, column), at) in places {
        let (y, x) = (row as u32, column as u32);
        editor.click_point(id, y, x);
        assert_eq!(cursor(&editor), at, "{row}:{column}");
    }
}

#[test]
fn a_cursor_at_a_fields_end_shows_after_its_text() {
    let mut editor = editor(TEA);
    let end = TEA.find(",12").unwrap();
    editor.current_mut().0.selections = SelectionSet::new(end);
    assert_eq!(shown_at(&editor), (1, 4));
    // At a number's start, on its first digit.
    editor.current_mut().0.selections = SelectionSet::new(end + 1);
    assert_eq!(shown_at(&editor), (1, COLUMN + 1));
}

#[test]
fn typing_keeps_the_line_lined_up_in_the_same_command() {
    let mut editor = editor(TEA);
    let id = editor.window().buffer();
    let end = TEA.find(",12").unwrap();
    editor.current_mut().0.selections = SelectionSet::new(end);
    editor.begin_command();
    let edit = Replacement {
        range: end..end,
        text: "x",
    };
    editor.apply_edits(id, &[edit]).unwrap();
    editor.end_command();
    editor.follow_cursor();
    let drawn = editor.current().1.drawn();
    let bar = editor.current().1.text().to_string().find(",12").unwrap();
    assert_eq!(drawn.offset_to_display_point(bar).column, COLUMN);
}

#[test]
fn only_lines_in_view_and_a_few_around_are_lined_up() {
    let text = format!("a,b\n{}", "xx,1\n".repeat(500));
    let mut editor = editor(&text);
    let padded = |editor: &Editor| -> Vec<usize> {
        let drawn = editor.current().1.drawn();
        let text = editor.current().1.text();
        (0..text.line_count() - 1)
            .filter(|&line| {
                drawn
                    .separator_at(text.line_start(line) + if line == 0 { 1 } else { 2 })
                    .is_some()
            })
            .collect()
    };
    assert_eq!(padded(&editor), (0..10).collect::<Vec<_>>());
    let far = editor.current().1.text().line_start(300);
    editor.current_mut().0.selections = SelectionSet::new(far);
    editor.follow_cursor();
    editor.line_up_tables();
    // Those of the view before stay, as nothing of them changed, and none between is read.
    let lines = padded(&editor);
    assert!(lines.contains(&300));
    let near = |line: &usize| *line < 10 || line.abs_diff(300) <= 6 + 2 * AROUND;
    assert!(lines.iter().all(near), "{lines:?}");
    assert!(!editor.line_up_tables(), "nothing is done again");
}

#[test]
fn going_up_and_down_keeps_to_the_column_as_it_shows() {
    let mut editor = editor(TEA);
    let widths = editor.cell_widths();
    let mut go = |from: usize, n: isize| {
        editor.current_mut().0.selections = set_at(&[from]);
        let shown = editor.table_to_move_in(n).unwrap();
        let (window, _) = editor.current_mut();
        window
            .selections
            .update(|selection| crate::motion::move_lines(&shown, selection, n, widths));
        cursor(&editor)
    };
    // From the last digit of `12` to that of `3`, and from a name's start to a name's start.
    let twelve = TEA.find("12").unwrap();
    assert_eq!(go(twelve + 1, 1), TEA.find("3\n").unwrap());
    assert_eq!(go(TEA.find("紅茶").unwrap(), 1), TEA.find("ほ").unwrap());
    // Far over the edge of what is in view.
    let text = format!("a,b\n{}", "xx,1\n".repeat(500));
    let mut far = super::tests::editor(&text);
    let shown = far.table_to_move_in(400).unwrap();
    assert!(
        shown
            .separator_at(far.current().1.text().line_start(400) + 2)
            .is_some()
    );
}

/// A table of `rows` rows of `k,v` under its names, in a window of six rows of text; `before` comes first.
fn long(before: &str, rows: usize) -> Editor {
    let body: String = (1..=rows).map(|k| format!("{k},v{k}\n")).collect();
    let mut buffer = Buffer::from_text("a.csv", &format!("{before}name,other\n{body}"));
    assert!(buffer.set_mode(Mode::Csv));
    let mut editor = Editor::with_buffer(buffer);
    editor.set_frame_size(FrameSize {
        rows: 8,
        columns: 60,
    });
    editor.line_up_tables();
    editor
}

/// The line of each row of the window `id` from its text area's top, that of the names first while they stay
/// over it.
fn lines_of(editor: &Editor, id: WindowId) -> Vec<usize> {
    let regions = *editor.regions(id).unwrap();
    let mut screen = Screen::default();
    let names = editor.names_screen(id, &mut screen);
    assert_eq!(names.is_some(), regions.names.rows == 1);
    if let Some(names) = names {
        assert_eq!(regions.names.row + 1, regions.text.row);
        assert_eq!(screen.rows()[0].line, names);
    }
    editor.screen_of(id, &mut screen);
    let rows = screen.in_view(regions.text.rows);
    names
        .into_iter()
        .chain(rows.iter().map(|row| row.line))
        .collect()
}

fn lines(editor: &Editor) -> Vec<usize> {
    lines_of(editor, editor.tiled().0.id())
}

fn go(editor: &mut Editor, line: usize) {
    let at = editor.current().1.text().line_start(line);
    editor.current_mut().0.selections = SelectionSet::new(at);
    editor.follow_cursor();
}

#[test]
fn the_names_stay_over_the_rows_once_the_view_is_past_them() {
    let mut editor = long("", 40);
    assert_eq!(lines(&editor), [0, 1, 2, 3, 4, 5]);
    go(&mut editor, 20);
    let shown = lines(&editor);
    assert_eq!((shown[0], shown.len()), (0, 6));
    assert_eq!(shown[1..], (16..21).collect::<Vec<_>>());
    // A frame lines up what came into view, and the next has nothing to do.
    editor.line_up_tables();
    assert!(!editor.line_up_tables());
}

/// The wheel and the line scrolls move what shows by as many rows as they are told, a row at a time over
/// the names too: nothing stands still, and nothing leaps.
#[test]
fn scrolling_moves_what_shows_by_as_many_rows_over_the_names_too() {
    for (before, names) in [("", 0), ("\n\n", 2), ("sep=,\n", 1)] {
        for step in [1, 2, 3, 5] {
            let mut editor = long(before, 60);
            let id = editor.tiled().0.id();
            let last = |editor: &Editor| *lines_of(editor, id).last().unwrap();
            let mut at = last(&editor);
            let start = lines(&editor);
            for _ in 0..8 {
                assert!(editor.scroll_view(id, step));
                editor.line_up_tables();
                assert_eq!(last(&editor), at + step as usize, "{before:?} by {step}");
                at = last(&editor);
                let top = lines(&editor);
                assert!(top[0] <= names, "{top:?}");
                assert!(top.windows(2).all(|two| two[0] < two[1]), "{top:?}");
            }
            for _ in 0..8 {
                assert!(editor.scroll_view(id, -step));
                editor.line_up_tables();
                assert_eq!(
                    last(&editor),
                    at - step as usize,
                    "{before:?} back by {step}"
                );
                at = last(&editor);
            }
            assert_eq!(lines(&editor), start);
        }
    }
    // By a page and back, and a top is always a whole row.
    let mut editor = long("", 60);
    assert!(editor.scroll_screen(true).unwrap());
    editor.line_up_tables();
    assert_eq!(lines(&editor), [0, 5, 6, 7, 8, 9]);
    assert!(editor.scroll_screen(false).unwrap());
    editor.line_up_tables();
    assert_eq!(lines(&editor), [0, 2, 3, 4, 5, 6]);
    assert_eq!(editor.window().vscroll(), 0);
}

#[test]
fn a_cursor_on_the_names_shows_the_row_itself() {
    let mut editor = long("", 40);
    // Up from the row under them, to the text's start, by a search, and to line 1.
    go(&mut editor, 20);
    for line in (0..20).rev() {
        go(&mut editor, line);
        let shown = lines(&editor);
        assert!(shown.contains(&line), "{line}: {shown:?}");
        let (window, buffer) = editor.current();
        let row = window.cursor_point(&buffer.drawn()).row;
        let top = window.scroll().start;
        assert!(buffer.text().offset_to_point(top).row <= row);
    }
    assert_eq!(lines(&editor), [0, 1, 2, 3, 4, 5]);
    go(&mut editor, 20);
    editor.isearch_begin(true, false);
    editor.isearch_add("name");
    editor.follow_cursor();
    assert_eq!(lines(&editor), [0, 1, 2, 3, 4, 5]);
    assert_eq!(cursor(&editor), 0);
}

#[test]
fn the_names_are_the_first_row_that_is_no_blank_line() {
    for (before, names) in [("\n\n", 2), ("sep=,\n", 1), ("sep=,\n\n", 2)] {
        let mut editor = long(before, 40);
        let id = editor.tiled().0.id();
        for _ in 0..names {
            assert!(editor.scroll_view(id, 1));
            editor.line_up_tables();
            assert!(editor.regions(id).unwrap().names.rows == 0, "{before:?}");
        }
        assert!(editor.scroll_view(id, 1));
        editor.line_up_tables();
        assert_eq!(lines(&editor)[0], names, "{before:?}");
        assert!(editor.regions(id).unwrap().names.rows == 1);
    }
}

#[test]
fn as_written_wrapped_or_with_no_names_none_stay() {
    let mut editor = long("", 40);
    let id = editor.window().buffer();
    go(&mut editor, 20);
    let none = |editor: &mut Editor| {
        editor.line_up_tables();
        let regions = *editor.regions(editor.tiled().0.id()).unwrap();
        (regions.names.rows, regions.text.rows) == (0, 6)
    };
    assert!(!none(&mut editor));
    editor.buffer_mut(id).unwrap().show_as_table(false);
    assert!(none(&mut editor));
    editor.buffer_mut(id).unwrap().show_as_table(true);
    assert!(!none(&mut editor));
    editor.set_wraps(id, true);
    assert!(none(&mut editor));
    editor.set_wraps(id, false);
    editor.line_up_tables();
    assert!(editor.buffer_mut(id).unwrap().set_column_names(false));
    assert!(none(&mut editor));
}

#[test]
fn each_window_keeps_its_own_and_a_short_one_none() {
    let mut editor = long("", 40);
    go(&mut editor, 20);
    editor.set_frame_size(FrameSize {
        rows: 16,
        columns: 60,
    });
    let first = editor.tiled().0.id();
    let taller = lines(&editor);
    assert_eq!((taller[0], taller.contains(&20)), (0, true));
    editor.split_window(Way::Down, false).unwrap();
    editor.line_up_tables();
    let other = (editor.frame().windows().iter().map(|(id, _)| *id))
        .find(|id| *id != first)
        .unwrap();
    for id in [first, other] {
        let shown = lines_of(&editor, id);
        assert!(shown[0] == 0 && shown[1] > 1, "{shown:?}");
    }
    // One goes back to the names, and the other stays where it was.
    let before = lines_of(&editor, other);
    go(&mut editor, 0);
    let mut of_both = [first, other].map(|id| lines_of(&editor, id));
    of_both.sort();
    assert!(
        of_both.contains(&before) || of_both[0][1] == 1,
        "{of_both:?}"
    );
    // With fewer than four rows none gives one up, and it has them again once it grows.
    editor.set_frame_size(FrameSize {
        rows: 8,
        columns: 60,
    });
    go(&mut editor, 20);
    for (id, regions) in editor.frame().windows().to_vec() {
        assert_eq!(regions.names.rows, 0, "{id:?} {regions:?}");
    }
    editor.set_frame_size(FrameSize {
        rows: 16,
        columns: 60,
    });
    editor.line_up_tables();
    assert_eq!(lines(&editor)[0], 0);
}

/// Laid out again, as at each change of the frame, a view under its names stays where it is.
#[test]
fn a_layout_leaves_a_view_under_its_names_where_it_is() {
    let mut editor = long("", 40);
    go(&mut editor, 40);
    let shown = lines(&editor);
    for columns in [61, 62, 60] {
        editor.set_frame_size(FrameSize { rows: 8, columns });
        editor.line_up_tables();
        assert_eq!(lines(&editor), shown);
    }
}

#[test]
fn a_click_on_the_names_is_on_no_text_and_what_is_copied_has_none_of_them() {
    let mut editor = long("", 40);
    go(&mut editor, 20);
    let id = editor.tiled().0.id();
    let regions = *editor.regions(id).unwrap();
    // The first row of the text is the one under the names.
    assert!(editor.click_point(id, 0, 0));
    assert_eq!(cursor(&editor), editor.current().1.text().line_start(16));
    assert!(!regions.text.contains(regions.names.row, 0));
    // A drag from there over the top edge goes on at the top row, as at any.
    assert!(editor.drag_point(id, 2, 1));
    let (window, buffer) = editor.current();
    let range = window.selections.primary().range();
    let text: String = buffer.text().chunks_in_range(range).collect();
    assert!(!text.contains("name"), "{text}");
}
