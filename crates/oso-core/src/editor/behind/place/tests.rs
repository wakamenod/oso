//! Tests of a list's place drawn in the window behind its float (ADR 0233): `C-.`'s marks and
//! `M-s l`'s lines.
//!
//! Must not depend on: the host's window, threads or I/O; a line search runs here, as the host
//! would.

use crate::buffer::Buffer;
use crate::editor::Editor;
use crate::editor::edit_tests::edit;
use crate::editor::project_search::LinesEnd;
use crate::editor::test_buffers::secret_buffer;
use crate::editor::{MatchCells, Preview};
use crate::frame::{CellRect, FrameSize};
use crate::window::Screen;

/// A hundred numbered lines, `needle` on every fifth.
fn lines() -> String {
    (1..=100)
        .map(|line| {
            if line % 5 == 0 {
                format!("line {line} needle\n")
            } else {
                format!("line {line}\n")
            }
        })
        .collect()
}

/// An editor in a frame of 20 rows by 80 columns, showing `a`, its cursor on line 2.
fn editor() -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_text("a", &lines()));
    editor.set_frame_size(FrameSize {
        rows: 20,
        columns: 80,
    });
    let start = start_of(&editor, 2);
    editor.current_mut().0.selections.move_primary(start);
    editor.follow_cursor();
    editor
}

/// The tiled window's buffer, which a prompt's float stands over.
fn shown(editor: &Editor) -> &Buffer {
    editor.buffer(editor.tiled().0.buffer()).unwrap()
}

/// Where line `line`, from 1, starts in the tiled window's buffer.
fn start_of(editor: &Editor, line: usize) -> usize {
    shown(editor).text().line_start(line - 1)
}

/// All `RET` or a jump would change: the window's buffer, cursors and view.
fn visible(editor: &Editor) -> String {
    let window = editor.tiled().0;
    format!(
        "{:?} {:?} {:?}",
        window.buffer(),
        window.selections,
        window.scroll()
    )
}

/// The line, from 1, the drawn window's cursor is on, and whether that line is in its view.
fn drawn_line(editor: &Editor) -> (usize, bool) {
    let id = editor.tiled().0.id();
    let (window, buffer, _) = editor.drawn_window(id).unwrap();
    let display = buffer.display();
    let row = window.cursor_row(&display);
    let top = window.top_row(&display);
    let line = buffer
        .text()
        .offset_to_point(window.selections.primary().cursor)
        .row
        + 1;
    (line, row >= top && row < top + window.size().rows)
}

/// Opens `C-.` over marks on lines 5 and 60, the newest first. The command has not ended: the
/// first place shows as the float opens.
fn marks(editor: &mut Editor) {
    for line in [60, 5] {
        let start = start_of(editor, line);
        editor.current_mut().0.selections.push_primary_mark(start);
    }
    editor.open_mark_list("Go to mark:").unwrap();
}

#[test]
fn c_dot_draws_the_window_at_the_selected_mark_and_moves_nothing() {
    let mut editor = editor();
    marks(&mut editor);
    let before = visible(&editor);
    let id = editor.tiled().0.id();
    let buffer = editor.tiled().0.buffer();
    let five = start_of(&editor, 5);
    assert_eq!(editor.place_behind(), Some((id, buffer, five)));
    assert_eq!(
        drawn_line(&editor),
        (5, true),
        "in view: the window's own view"
    );
    assert_eq!(
        editor.drawn_window(id).unwrap().0.scroll(),
        editor.tiled().0.scroll(),
        "a place in view keeps the window's view"
    );
    editor.move_completion(1).unwrap();
    editor.follow_cursor();
    assert_eq!(drawn_line(&editor), (60, true), "out of view: recentred");
    let (window, shown, _) = editor.drawn_window(id).unwrap();
    let display = shown.display();
    let middle = window.size().rows / 2;
    assert_eq!(
        window.cursor_row(&display) - window.top_row(&display),
        middle,
        "the place's line halfway down"
    );
    assert_eq!(visible(&editor), before, "the window itself never moved");
    editor.quit();
    editor.follow_cursor();
    assert_eq!(editor.place_behind(), None);
    assert_eq!(
        visible(&editor),
        before,
        "C-g puts nothing back, as nothing moved"
    );
    assert_eq!(drawn_line(&editor), (2, true));
}

#[test]
fn the_list_takes_the_floats_width() {
    let mut editor = editor();
    marks(&mut editor);
    let layout = editor.prompt_layout().unwrap();
    assert_eq!(
        layout.regions.preview.columns, 0,
        "no preview beside the list"
    );
}

#[test]
fn a_buffer_that_may_hold_secrets_is_never_drawn_at_a_place() {
    let mut editor = Editor::with_buffer(secret_buffer());
    editor.set_frame_size(FrameSize {
        rows: 20,
        columns: 80,
    });
    let id = editor.window().buffer();
    let at = editor.buffer(id).unwrap().text().len();
    editor.current_mut().0.selections.push_primary_mark(at);
    editor.open_mark_list("Go to mark:").unwrap();
    editor.follow_cursor();
    assert_eq!(editor.place_behind(), None);
    assert_eq!(editor.window_behind(), None, "the window draws its own");
    assert_eq!(editor.preview(), Some(Preview::Withheld), "the row says so");
}

/// Opens `M-s l` on the window's buffer, types `typed`, and takes in what its search found.
fn search_lines(editor: &mut Editor, typed: &str) {
    if editor.prompt().is_none() {
        editor.open_line_search("consult-line").unwrap();
    }
    let id = editor.prompt().unwrap().buffer();
    let end = editor.buffer(id).unwrap().text().len();
    editor.apply_edits(id, &[edit(end..end, typed)]).unwrap();
    editor.match_completion();
    editor.follow_cursor();
    let request = editor.take_line_search_request().expect("a search");
    let mut rows = Vec::new();
    let end = request.run(&mut |row| {
        rows.extend(row);
        true
    });
    let LinesEnd::Ended(end) = end else {
        panic!("stopped");
    };
    editor.lines_found(request.generation, rows, Some(end));
}

#[test]
fn m_s_l_draws_the_selected_match_with_its_line_and_the_matches_in_view() {
    let mut editor = editor();
    let before = visible(&editor);
    search_lines(&mut editor, "needle");
    let id = editor.tiled().0.id();
    let buffer = editor.tiled().0.buffer();
    // The first row is the nearest match at or after the cursor's line: line 5.
    let five = start_of(&editor, 5) + "line 5 ".len();
    assert_eq!(editor.place_behind(), Some((id, buffer, five)));
    assert_eq!(drawn_line(&editor), (5, true));
    let mut screen = Screen::default();
    editor.drawn_screen_of(id, &mut screen);
    let (mut band, mut matches) = (Vec::new(), MatchCells::default());
    editor.place_cells(id, &screen, &mut band, &mut matches);
    let (_, _, regions) = editor.drawn_window(id).unwrap();
    let top = editor
        .drawn_window(id)
        .unwrap()
        .0
        .top_row(&shown(&editor).display());
    let row = regions.text.row + 4 - top;
    assert_eq!(
        band,
        [CellRect {
            row,
            rows: 1,
            ..regions.text
        }],
        "the place's line across the window"
    );
    assert_eq!(matches.current.len(), 1, "the place's match");
    assert_eq!(matches.current[0].row, row);
    assert!(!matches.others.is_empty(), "the other matches in view");
    assert_eq!(visible(&editor), before, "the window itself never moved");
}

#[test]
fn the_last_place_stays_while_a_search_has_no_rows_yet() {
    let mut editor = editor();
    search_lines(&mut editor, "needle");
    let kept = editor.place_behind();
    assert!(kept.is_some());
    // A key starts a new search, whose rows have not come.
    let id = editor.prompt().unwrap().buffer();
    let end = editor.buffer(id).unwrap().text().len();
    editor.apply_edits(id, &[edit(end..end, " 9")]).unwrap();
    editor.match_completion();
    editor.follow_cursor();
    assert_eq!(
        editor.place_behind(),
        kept,
        "not the window's own place for a moment"
    );
}

#[test]
fn c_dot_draws_its_places_line_and_no_matches() {
    let mut editor = editor();
    marks(&mut editor);
    let mut screen = Screen::default();
    let (mut band, mut matches) = (Vec::new(), MatchCells::default());
    let id = editor.tiled().0.id();
    editor.drawn_screen_of(id, &mut screen);
    editor.place_cells(id, &screen, &mut band, &mut matches);
    assert_eq!(band.len(), 1, "the place's line");
    assert!(matches.current.is_empty(), "C-. searches nothing");
    assert!(matches.others.is_empty());
}

/// Opens `consult-goto-line`'s prompt if none is open, and types `typed` in it.
fn goto_line(editor: &mut Editor, typed: &str) {
    if editor.prompt().is_none() {
        editor
            .open_line_prompt("Go to line: ", "consult-goto-line")
            .unwrap();
    }
    let id = editor.prompt().unwrap().buffer();
    let end = editor.buffer(id).unwrap().text().len();
    editor.apply_edits(id, &[edit(end..end, typed)]).unwrap();
    editor.follow_cursor();
}

/// The gutter's columns of the window drawn for the tiled window.
fn drawn_gutter(editor: &Editor) -> usize {
    let id = editor.tiled().0.id();
    editor.drawn_window(id).unwrap().2.gutter.columns
}

#[test]
fn m_g_m_g_draws_the_line_typed_with_line_numbers_and_moves_nothing() {
    let mut editor = editor();
    let before = visible(&editor);
    let (id, buffer) = (editor.tiled().0.id(), editor.tiled().0.buffer());
    goto_line(&mut editor, "");
    let two = start_of(&editor, 2);
    assert_eq!(
        editor.place_behind(),
        Some((id, buffer, two)),
        "nothing typed: the window's own place"
    );
    assert!(drawn_gutter(&editor) > 0, "line numbers while it reads");
    assert_eq!(drawn_line(&editor), (2, true));
    goto_line(&mut editor, "6");
    assert_eq!(drawn_line(&editor), (6, true), "previewed as typed");
    goto_line(&mut editor, "0");
    assert_eq!(drawn_line(&editor), (60, true), "out of view: recentred");
    assert_eq!(visible(&editor), before, "the window itself never moved");
    editor.quit();
    editor.follow_cursor();
    assert_eq!(editor.place_behind(), None);
    assert_eq!(visible(&editor), before);
    let id = editor.tiled().0.id();
    let own = editor.frame().regions(id).unwrap().gutter.columns;
    assert_eq!(own, 0, "line numbers stay off in the window itself");
}

#[test]
fn m_g_m_g_keeps_the_line_numbers_on_as_they_are() {
    let mut editor = editor();
    let mut aids = editor.visual_aids();
    aids.line_numbers = true;
    editor.set_visual_aids(aids);
    editor.follow_cursor();
    let id = editor.tiled().0.id();
    let own = editor.frame().regions(id).unwrap().gutter.columns;
    goto_line(&mut editor, "50");
    assert_eq!(drawn_gutter(&editor), own);
}

#[test]
fn m_g_m_g_reads_a_column_and_puts_a_line_past_the_end_on_the_last() {
    let editor = editor();
    let three = start_of(&editor, 3);
    // The text ends in a newline: its last line is the empty one after, as in Emacs.
    let last = shown(&editor).text().len();
    let at = |typed| editor.typed_line_offset(typed);
    assert_eq!(at("3"), Some(three));
    assert_eq!(at("3:"), Some(three));
    assert_eq!(at("3:2"), Some(three + 2));
    assert_eq!(at("3:99"), Some(three + "line 3".len()), "the line's end");
    assert_eq!(at("999"), Some(last));
    assert_eq!(at("99999999999999999999999"), Some(last));
    assert_eq!(at("0"), Some(0));
    for refused in ["", "x", ":3", "3:x", "-1", " 3", "3:2:1"] {
        assert_eq!(at(refused), None, "{refused:?}");
    }
}

#[test]
fn m_g_m_g_says_enter_a_number_for_other_text_and_stays_open() {
    let mut editor = editor();
    goto_line(&mut editor, "6");
    goto_line(&mut editor, "x");
    let prompt = editor.prompt().unwrap();
    assert_eq!(prompt.message(), Some("Enter a number."));
    assert_eq!(
        drawn_line(&editor),
        (2, true),
        "no preview: the window's own"
    );
    assert!(editor.submit_prompt().is_err());
    assert!(editor.prompt().is_some(), "RET leaves it open");
    assert_eq!(editor.prompt().unwrap().message(), Some("Enter a number."));
}

#[test]
fn m_g_m_g_never_draws_a_buffer_that_may_hold_secrets() {
    let mut editor = Editor::with_buffer(secret_buffer());
    editor.set_frame_size(FrameSize {
        rows: 20,
        columns: 80,
    });
    goto_line(&mut editor, "1");
    assert_eq!(editor.place_behind(), None);
    assert_eq!(editor.window_behind(), None, "the window draws its own");
}
