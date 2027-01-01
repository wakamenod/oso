//! Tests of the fields that are cut and of the one that a window shows whole (ADR 0384, step 5).
//!
//! Must not depend on: `command` or `keymap`.

use super::super::tables::tests::{cell, cursor, editor, shown_at};
use super::*;
use crate::editor::edit_tests::plain_edit;
use crate::frame::{FrameSize, Way};
use crate::kill::Direction;
use crate::selection::{MarkActive, Selection, SelectionSet};
use crate::window::ViewSize;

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

/// The line of the table whose field is open in the selected window, as it shows.
fn open_line(editor: &mut Editor) -> Option<usize> {
    editor.line_up_tables();
    let id = editor.tiled().0.id();
    for row in 0..editor.current().1.drawn().row_count() {
        assert!(
            editor.current().1.drawn().row_cells(row) <= 44,
            "always cut"
        );
    }
    let mut screen = Screen::default();
    (editor.field_box(id, &mut screen))?;
    Some(screen.rows()[0].line)
}

fn is_open(editor: &mut Editor, row: usize) -> bool {
    open_line(editor) == Some(row)
}

/// The lines of the open field as they are drawn, and where.
fn field(editor: &Editor) -> Option<(Vec<String>, CellRect)> {
    let mut screen = Screen::default();
    let FieldBox { area, text } = editor.field_box(editor.tiled().0.id(), &mut screen)?;
    let lines = screen.rows().iter().map(|row| {
        let clusters = text.clusters(DisplayPoint::new(row.line, screen.drawn(row).start));
        let shown = clusters.take_while(|it| it.column < screen.drawn(row).end);
        shown.map(|it| it.text).collect::<String>()
    });
    Some((lines.collect(), area))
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
    let (lines, area) = field(&editor).unwrap();
    assert_eq!(lines, ["x".repeat(39), format!("{} ", "x".repeat(31))]);
    assert_eq!(
        area,
        CellRect {
            row: 1,
            column: 0,
            rows: 2,
            columns: 40
        }
    );
    assert_eq!(place(&editor), (2, 21));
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
    assert!(is_open(&mut editor, 2));
    // And it stays open as what is before it is written.
    write(&mut editor, 1, "name");
    write(&mut editor, x + 9, "\n");
    assert!(is_open(&mut editor, 3));
}

#[test]
fn a_search_opens_the_field_that_hides_what_it_found() {
    let hidden = format!("{}needle", "x".repeat(60));
    let text = format!("name,n\nneedle {hidden},1\n{hidden},2\n");
    let mut editor = editor(&text);
    editor.isearch_begin(false, false);
    editor.isearch_add("needle");
    editor.follow_cursor();
    assert_eq!(open_line(&mut editor), None, "it is in what shows");
    editor.isearch_repeat(false);
    editor.follow_cursor();
    assert_eq!(open_line(&mut editor), Some(1));
    editor.isearch_repeat(false);
    editor.follow_cursor();
    assert_eq!(open_line(&mut editor), Some(2));
    // Its hits are marked where they are in the field.
    let mut screen = Screen::default();
    let id = editor.tiled().0.id();
    let place = editor.field_box(id, &mut screen).unwrap();
    let mut cells = MatchCells::default();
    editor.field_match_cells(id, (&place, &screen), &mut cells);
    assert_eq!(cells.current, [cell(3, 21, 6)]);
    editor.isearch_exit();
    editor.follow_cursor();
    assert_eq!(open_line(&mut editor), Some(2));
}

/// Where the cursor shows: the row of the text area and the column in it.
fn place(editor: &Editor) -> (usize, usize) {
    let (window, buffer) = editor.current();
    let display = buffer.drawn();
    let (row, origin, lead) =
        (window.cursor_place((&display, editor.row_heights()), editor.preedit())).unwrap();
    (row, lead + window.cursor_point(&display).column - origin)
}

/// The rows of the window: a line of the table, or a row that its open field adds.
fn shown_rows(editor: &Editor) -> Vec<(usize, bool)> {
    let screen = editor.screen_now();
    screen
        .rows()
        .iter()
        .map(|row| (row.line, row.block.is_some()))
        .collect()
}

/// A table in a window of `rows` rows with a field of 210 cells on line 1, open, the cursor in it at `at`.
fn tall(rows: usize, at: usize) -> (Editor, usize) {
    let text = format!(
        "a,name,n\n1,{},9\n{}",
        "x".repeat(210),
        "2,y,8\n".repeat(30)
    );
    let mut editor = editor(&text);
    editor.set_view_size(ViewSize::new(rows, 60));
    let start = text.find('x').unwrap();
    put_cursor(&mut editor, start + at);
    assert!(editor.toggle_field());
    editor.follow_cursor();
    (editor, start)
}

#[test]
fn an_open_field_adds_rows_under_its_line_and_moves_none_sideways() {
    let (editor, start) = tall(10, 0);
    let under: Vec<_> = (1..=5).map(|_| (1, true)).collect();
    let rows = [
        vec![(0, false), (1, false)],
        under,
        vec![(2, false), (3, false), (4, false)],
    ]
    .concat();
    assert_eq!(shown_rows(&editor), rows);
    let (lines, area) = field(&editor).unwrap();
    assert_eq!(
        (lines.len(), area),
        (
            6,
            CellRect {
                row: 1,
                column: 2,
                rows: 6,
                columns: 40
            }
        )
    );
    assert_eq!(lines[5], format!("{} ", "x".repeat(15)));
    // The band of its line goes over all of them, and a number is on the first.
    let id = editor.tiled().0.id();
    let band = editor.current_line_cells(id, &editor.screen_now());
    assert!(band.is_none_or(|band| (band.row, band.rows) == (1, 6)));
    // Rows count them, and places go to them and back.
    let (window, buffer) = editor.current();
    let display = buffer.drawn();
    let rows = window.rows(&display);
    assert_eq!(rows.count(), display.row_count() + 5);
    for row in 0..rows.count() {
        assert_eq!(rows.row_of(rows.start(row)), row, "{row}");
    }
    assert_eq!(rows.row_of(start + 210), 6);
    assert_eq!(
        rows.row_of(start + 211),
        1,
        "the fields after it are on its line"
    );
}

#[test]
fn a_field_of_whole_lines_has_a_place_for_the_cursor_after_it() {
    let text = format!("name,n\n{},1\n{}\n", "x".repeat(78), "y".repeat(78));
    let mut editor = editor(&text);
    for (c, line) in [('x', 1), ('y', 2)] {
        let end = text.rfind(c).unwrap() + 1;
        put_cursor(&mut editor, end);
        assert!(editor.toggle_field());
        editor.follow_cursor();
        assert_eq!(field(&editor).unwrap().0.len(), 2);
        assert_eq!(place(&editor), (line + 1, 39));
    }
}

/// It breaks as any text that wraps: after blanks, one of which may hang in the last cell, and between
/// Japanese characters, with no `。` at the start of a line.
#[test]
fn an_open_field_breaks_at_words() {
    for (text, lines) in [
        (
            "The supplier changed the box size; count the pieces again before the weekly order",
            [
                "The supplier changed the box size; ",
                "count the pieces again before the ",
                "weekly order ",
            ]
            .map(str::to_owned)
            .to_vec(),
        ),
        (
            &format!("{}。次", "茶".repeat(19)),
            vec!["茶".repeat(18), "茶。次 ".to_owned()],
        ),
    ] {
        let mut editor = editor(&format!("name,n\n{text},1\n"));
        put_cursor(&mut editor, 7);
        assert!(editor.toggle_field());
        editor.follow_cursor();
        assert_eq!(field(&editor).unwrap().0, lines);
    }
}

#[test]
fn a_field_of_too_many_lines_stays_cut_and_says_so() {
    for (cells, opens) in [(38_000, true), (40_000, false)] {
        let mut editor = editor(&format!("name,n\n{},1\n", "x".repeat(cells)));
        put_cursor(&mut editor, 9);
        assert!(editor.toggle_field());
        assert_eq!(field(&editor).is_some(), opens, "{cells}");
        let mut status = crate::editor::Status::default();
        editor.status_into(editor.tiled().0.id(), &mut status);
        assert_eq!(status.echo.contains("too long to open"), !opens);
    }
}

/// A field taller than its window is gone through as text is: the view follows the cursor, and its top may be
/// in the field.
#[test]
fn a_field_taller_than_the_window_scrolls_with_the_cursor() {
    let (mut editor, start) = tall(4, 0);
    for at in (0..=210).chain((0..=210).rev()) {
        put_cursor(&mut editor, start + at);
        let (row, column) = place(&editor);
        assert!(row < editor.window().size().rows, "{at}");
        assert_eq!(column, 2 + at % 39, "{at}");
        let (_, area) = field(&editor).unwrap();
        assert!(area.rows <= 4 && area.rows >= 1);
    }
    // By the wheel the whole goes by, a row at a time, and comes back to where it was.
    put_cursor(&mut editor, start);
    let id = editor.tiled().0.id();
    let tops = |editor: &mut Editor, n: isize| {
        editor.scroll_view(id, n);
        editor.top_row()
    };
    let down: Vec<usize> = (0..3).map(|_| tops(&mut editor, 1)).collect();
    assert!(down.windows(2).all(|two| two[1] == two[0] + 1), "{down:?}");
}

/// In a window with room for the field's column nothing moves sideways, wherever in it the cursor goes, and as it
/// opens and closes.
#[test]
fn going_through_an_open_field_moves_nothing_sideways() {
    for rows in [4, 12] {
        let (mut editor, start) = tall(rows, 0);
        for at in (0..=210).chain((0..=210).rev()) {
            put_cursor(&mut editor, start + at);
            assert!(field(&editor).is_some());
            assert_eq!(editor.window().scroll().left, 0, "{at}");
        }
        for at in [0, 30, 120, 210] {
            put_cursor(&mut editor, start + at);
            for _ in 0..2 {
                assert!(editor.toggle_field());
                editor.follow_cursor();
                assert_eq!(editor.window().scroll().left, 0, "{at}");
            }
        }
    }
}

/// With room for the field's column but not for all before it, the view goes aside as far as shows the column
/// whole, and no further.
#[test]
fn a_narrow_window_goes_aside_as_far_as_shows_the_field_s_column() {
    let before = "a".repeat(30);
    let text = format!("one,name,n\n{before},{},1\n", "x".repeat(210));
    let mut editor = editor(&text);
    let start = text.find('x').unwrap();
    for columns in [60, 50, 41] {
        editor.set_view_size(ViewSize::new(12, columns));
        for at in [0, 20, 39, 100, 210, 0] {
            put_cursor(&mut editor, start + at);
            editor.line_up_tables();
            if field(&editor).is_none() {
                assert!(editor.toggle_field());
                editor.follow_cursor();
            }
            let (_, area) = field(&editor).unwrap();
            assert_eq!(
                (area.column, area.columns),
                (columns - 40, 40),
                "{columns} {at}"
            );
            assert_eq!(editor.window().scroll().left, 31 + 40 - columns);
        }
    }
}

#[test]
fn a_click_in_an_open_field_goes_to_what_shows_there() {
    let (mut editor, start) = tall(12, 0);
    let id = editor.tiled().0.id();
    let click = |editor: &mut Editor, row: u32, column: u32| {
        assert!(editor.click_point(id, row, column));
        editor.follow_cursor();
        (cursor(editor), open_line(editor).is_some())
    };
    assert_eq!(click(&mut editor, 1, 2), (start, true));
    assert_eq!(click(&mut editor, 3, 7), (start + 83, true));
    assert_eq!(
        click(&mut editor, 6, 30),
        (start + 210, true),
        "past its end"
    );
    // Beside it is its line, and the field closes.
    let (at, open) = click(&mut editor, 3, 0);
    assert!(at < start && !open);
}

#[test]
fn a_second_window_has_none_of_the_rows() {
    let (mut editor, _) = tall(30, 50);
    let one = editor.tiled().0.id();
    editor.set_frame_size(FrameSize {
        rows: 40,
        columns: 130,
    });
    let other = editor.split_window(Way::Across, false).unwrap();
    let _ = other;
    editor.line_up_tables();
    let id = (editor.frame().windows().iter().map(|(id, _)| *id))
        .find(|id| *id != one)
        .unwrap();
    let mut screen = Screen::default();
    let open: Vec<bool> = [one, id]
        .iter()
        .map(|id| editor.field_box(*id, &mut screen).is_some())
        .collect();
    assert_eq!(open, [true, false]);
    editor.screen_of(id, &mut screen);
    assert!(screen.rows().iter().all(|row| row.block.is_none()));
}

/// What an input method composes in an open field is in it, and the field makes room for it.
#[test]
fn what_is_composed_in_an_open_field_shows_in_it() {
    let (mut editor, start) = tall(12, 76);
    let composed = crate::display_map::Preedit::new("にほんご".to_owned(), None);
    editor.set_preedit(Some(composed));
    let mut screen = Screen::default();
    let id = editor.tiled().0.id();
    let _ = editor.field_box(id, &mut screen).unwrap();
    assert!(screen.preedit().is_some());
    // The text after it is pushed on, and may break after it: a line more.
    assert_eq!(screen.rows().len(), 7);
    assert_eq!(place(&editor), (2, 2 + 37));
    // The table's row is not pushed.
    assert!(editor.screen_now().preedit().is_none());
    editor.set_preedit(None);
    assert_eq!(cursor(&editor), start + 76);
}

/// `C-v` goes on by the window's rows, those of the field among them.
#[test]
fn a_page_down_counts_the_rows_of_the_field() {
    let (mut editor, _) = tall(8, 0);
    let before = shown_rows(&editor);
    let id = editor.tiled().0.id();
    editor.scroll_view(id, 6);
    let after = shown_rows(&editor);
    assert_eq!(before[6..8], [(1, true), (2, false)]);
    // The names take a row once the view is past them, so a row more goes by.
    assert_eq!(after[0], (2, false), "{after:?}");
    assert_eq!(
        open_line(&mut editor),
        None,
        "the cursor went along, out of it"
    );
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

/// A label in an open field would be under it, and one in what is hidden has no place, so neither gets one.
#[test]
fn a_jump_leaves_out_an_open_field_and_what_is_hidden() {
    let long = format!("needle {} needle", "x".repeat(60));
    let text = format!("name,n\nneedle,1\n{long},2\n{long},3\n");
    let mut editor = editor(&text);
    let second = text.find("needle x").unwrap();
    let third = text.rfind("needle x").unwrap();
    let starts = |editor: &mut Editor| {
        assert!(editor.jump_begin(crate::jump::Kind::Char, false));
        editor.jump_add("needle");
        let candidates = &editor.jump().unwrap().candidates;
        let mut starts: Vec<usize> = candidates.iter().map(|it| it.range.start).collect();
        editor.jump_end();
        starts.sort_unstable();
        starts
    };
    put_cursor(&mut editor, second);
    assert_eq!(starts(&mut editor), [7, second, third]);
    assert!(editor.toggle_field());
    editor.follow_cursor();
    assert_eq!(starts(&mut editor), [7, third]);
}

#[test]
fn typing_with_several_cursors_opens_no_field() {
    let (mut editor, text) = long_table();
    let (x, y) = (text.find('x').unwrap(), text.find('y').unwrap());
    let two = vec![Selection::at(x + 50), Selection::at(y + 50)];
    editor.current_mut().0.selections = SelectionSet::from_parts(two, 0).unwrap();
    let id = editor.window().buffer();
    plain_edit(&mut editor, id, x + 50..x + 50, "a");
    editor.follow_cursor();
    assert_eq!(open_line(&mut editor), None);
}
