//! Tests of a git status's titles (ADR 0354, step 8): its sections, drawn at the scale, with
//! what a click, motion, a refresh, a second window and the window's bottom edge make of them.
//!
//! Must not depend on: the host's threads, files or processes.

use super::{GitHeading, GitShown};
use crate::buffer::BufferId;
use crate::editor::Editor;
use crate::frame::{FrameSize, PixelGrid, Way};
use crate::load::{LoadSnapshot, decode_all};
use crate::motion;
use crate::project::ProjectId;
use crate::selection::SelectionSet;
use crate::syntax::Highlights;
use crate::window::{Screen, WindowId};

/// A status with two sections, of which one names a branch in Japanese.
const TITLED: &str = "Head:     main\n\nUnstaged changes (1)\nM  src/a.rs  +1 -0\n\n\
    Unpushed to origin/作業 (1)\nabc1234 A subject\n";

/// [`TITLED`] in a window, in cells of 10 × 20 px, a title's 12 × 24.
fn titled(rows: usize) -> (Editor, BufferId, &'static str) {
    let mut editor = Editor::default();
    editor.set_frame_size(FrameSize { rows, columns: 40 });
    editor.set_pixel_grid(PixelGrid::new(10.0, 20.0).with_scaled(12.0, 24.0));
    let id = editor.add_git_status(ProjectId(0), "*git: oso*");
    editor.show(id);
    let mut status = shown(TITLED, &[2, 5], 0);
    status.outline.insert(1, GitHeading { line: 3, depth: 1 });
    editor.set_git_text(id, load(TITLED), status);
    (editor, id, TITLED)
}

fn load(text: &str) -> LoadSnapshot {
    decode_all(text.as_bytes(), Default::default())
}

/// `text`'s, with sections at `titles` and point on `line`.
fn shown(text: &str, titles: &[usize], line: usize) -> GitShown {
    GitShown {
        highlights: Highlights::new(text.len()),
        outline: (titles.iter())
            .map(|&line| GitHeading { line, depth: 0 })
            .collect(),
        line,
        lines: Vec::new(),
    }
}

#[test]
fn a_statuss_sections_are_titles_and_its_files_are_not() {
    let (mut editor, id, text) = titled(12);
    let mut screen = Screen::default();
    editor.screen_of(editor.window().id(), &mut screen);
    let rows: Vec<_> = (screen.rows()[..7].iter())
        .map(|row| (row.top, row.height, row.scaled))
        .collect();
    assert_eq!(
        rows,
        [
            (0, 20, false),
            (20, 20, false),
            (40, 24, true),
            (64, 20, false),
            (84, 20, false),
            (104, 24, true),
            (128, 20, false),
        ]
    );
    // A text with no section has no title left.
    editor.set_git_text(id, load(text), shown(text, &[], 0));
    assert!(!editor.buffer(id).unwrap().display().has_scaled_lines());
}

#[test]
fn a_graphs_headings_keep_the_texts_size() {
    let mut editor = Editor::default();
    let id = editor.add_git_graph(ProjectId(0), "*graph: oso*");
    editor.set_git_text(id, load(TITLED), shown(TITLED, &[2, 5], 0));
    assert_eq!(editor.git_outline(id).len(), 2);
    assert!(!editor.buffer(id).unwrap().display().has_scaled_lines());
}

#[test]
fn clicks_and_motion_find_a_title_and_the_rows_beside_it() {
    let (mut editor, _, text) = titled(12);
    let window = editor.window().id();
    let cursor = |editor: &Editor| editor.window().selections.primary().cursor;
    // The last pixel of the row above, a title's first and last, and the first below it.
    for (y, line) in [
        (39, 1),
        (40, 2),
        (63, 2),
        (64, 3),
        (103, 4),
        (104, 5),
        (127, 5),
        (128, 6),
    ] {
        assert!(editor.click_point(window, y, 0));
        let start = text
            .split_inclusive('\n')
            .take(line)
            .map(str::len)
            .sum::<usize>();
        assert_eq!(cursor(&editor), start, "pixel {y} is on line {line}");
    }
    // Two cells a wide character: `作` is a title's cells 19 and 20, `業` 21 and 22.
    for (x, what) in [
        (18 * 12, "/"),
        (19 * 12, "作"),
        (21 * 12 - 1, "作"),
        (21 * 12, "業"),
    ] {
        assert!(editor.click_point(window, 110, x));
        let on = &text[cursor(&editor)..];
        assert!(on.starts_with(what), "pixel {x} is on {what}, not {on:.6?}");
    }
    // Down through both titles and back up, at the start and at a column. A title's cell is
    // the one under the column's pixels: 6 cells of 10 px are 5 of 12.
    let widths = editor.cell_widths();
    for column in [0, 6] {
        editor.current_mut().0.selections = SelectionSet::new(column);
        for (motion, lines) in [(1isize, [1, 2, 3, 4, 5, 6]), (-1, [5, 4, 3, 2, 1, 0])] {
            for line in lines {
                let (window, buffer) = editor.current_mut();
                let display = buffer.display();
                let _ = (window.selections)
                    .update(|selection| motion::move_lines(&display, selection, motion, widths));
                let point = display.offset_to_display_point(cursor(&editor));
                let cells = match line {
                    1 | 4 => 0,
                    2 | 5 => column * 10 / 12,
                    _ => column,
                };
                assert_eq!((point.row, point.column), (line, cells));
            }
        }
    }
}

/// The heights and scales of the rows window `id` shows of the text, in order.
fn heights(editor: &Editor, id: WindowId, rows: usize) -> Vec<u32> {
    let mut screen = Screen::default();
    editor.screen_of(id, &mut screen);
    (screen.rows().iter().take(rows))
        .map(|row| row.height)
        .collect()
}

#[test]
fn a_status_read_again_keeps_point_on_its_title_folded_or_not() {
    const FOLDED: &str = "Head:     main\n\nUnstaged changes (1)…\n\n\
        Unpushed to origin/作業 (1)\nabc1234 A subject\n";
    let (mut editor, id, text) = titled(12);
    let window = editor.window().id();
    assert!(editor.click_point(window, 50, 0));
    assert_eq!(editor.git_points(id), [(window, 2)]);
    // Folded: the section's own title, then the next one closer.
    editor.set_git_text(id, load(FOLDED), shown(FOLDED, &[2, 4], 2));
    assert_eq!(editor.git_points(id), [(window, 2)]);
    assert_eq!(heights(&editor, window, 6), [20, 20, 24, 20, 24, 20]);
    // The input method's place, and so the cursor's, is the title's cell.
    let grid = PixelGrid::new(10.0, 20.0).with_scaled(12.0, 24.0);
    assert_eq!(editor.cursor_area(grid).unwrap().height, 24.0);
    // Shown again, then read again with a line more above it: no title is where one was.
    editor.set_git_text(id, load(text), shown(text, &[2, 5], 2));
    assert_eq!(heights(&editor, window, 7), [20, 20, 24, 20, 20, 24, 20]);
    let more = text.replacen('\n', "\nUpstream: origin/main\n", 1);
    editor.set_git_text(id, load(&more), shown(&more, &[3, 6], 3));
    assert_eq!(editor.git_points(id), [(window, 3)]);
    assert_eq!(
        heights(&editor, window, 8),
        [20, 20, 20, 24, 20, 20, 24, 20]
    );
}

#[test]
fn two_windows_of_different_widths_show_the_titles_alike() {
    let (mut editor, id, text) = titled(12);
    let wide = editor.window().id();
    editor.set_frame_size(FrameSize {
        rows: 12,
        columns: 60,
    });
    let narrow = editor.split_window(Way::Across, false).unwrap();
    editor.resize_window(Way::Across, 8).unwrap();
    let screen_of = |editor: &Editor, id| {
        let mut screen = Screen::default();
        editor.screen_of(id, &mut screen);
        screen
    };
    let (one, other) = (screen_of(&editor, wide), screen_of(&editor, narrow));
    assert!(one.columns() > other.columns());
    for screen in [&one, &other] {
        let title = &screen.rows()[5];
        assert_eq!((title.top, title.height, title.scaled), (104, 24, true));
        assert_eq!(screen.row_columns(title), screen.columns() * 10 / 12);
    }
    // At the end of the title the narrow window shows it from further right, whole cells in.
    editor.select_window(narrow);
    let end = text.find(" (1)\nabc").unwrap() + 4;
    editor.current_mut().0.selections = SelectionSet::new(end);
    editor.follow_cursor();
    let other = screen_of(&editor, narrow);
    let title = &other.rows()[5];
    let last = 27 - other.left();
    assert!(
        other.left() > 0 && last < other.row_columns(title),
        "{last}"
    );
    assert_eq!(heights(&editor, wide, 7), [20, 20, 24, 20, 20, 24, 20]);
    assert_eq!(editor.git_outline(id).len(), 3);
}

#[test]
fn a_title_at_the_windows_bottom_is_shown_cut_until_point_is_on_it() {
    // Every height that puts a title at the bottom edge, and one more and less.
    for rows in 4..12 {
        let (mut editor, _, _) = titled(rows);
        let window = editor.window().id();
        let tall = editor.regions(window).unwrap().text.rows as u32 * 20;
        let mut screen = Screen::default();
        editor.screen_of(window, &mut screen);
        // What the window's pixels reach is on the screen, a title of which some shows too.
        let tops = [0, 20, 40, 64, 84, 104, 128];
        let reached = tops.iter().filter(|top| **top < tall).count();
        assert!(screen.rows().len() >= reached, "{rows} rows");
        let widths = editor.cell_widths();
        for line in 1..=6 {
            let (view, buffer) = editor.current_mut();
            let display = buffer.display();
            let _ = (view.selections)
                .update(|selection| motion::move_lines(&display, selection, 1, widths));
            editor.follow_cursor();
            editor.screen_of(window, &mut screen);
            let start = screen.vscroll();
            let row = (screen.rows().iter())
                .find(|row| row.line == line)
                .unwrap_or_else(|| panic!("line {line} is not in {rows} rows"));
            let title = [2, 5].contains(&line);
            assert_eq!(row.scaled, title);
            assert!(
                row.top + row.height - start <= tall,
                "line {line} is cut in {rows} rows"
            );
        }
    }
}
