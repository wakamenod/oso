//! Tests of the search card (ADR 0301, B2b): when it shows, where, what it says while the echo
//! line says something else, and where an input method composes in it.
//!
//! Must not depend on: `command` or `keymap`; these run on the editor alone.

use super::super::{Editor, Status};
use crate::buffer::{Buffer, Mode};
use crate::display_map::Preedit;
use crate::frame::{CellRect, FloatFamily, FrameSize, PixelGrid, Way};
use crate::window::{DockSlot, ViewSize};

/// An editor of 40 lines whose searches are literal, under toasts.
fn editor() -> Editor {
    let text: String = (1..=40)
        .map(|line| format!("line {line} of the file\n"))
        .collect();
    let mut editor = Editor::with_buffer(Buffer::from_text("notes.txt", &text));
    editor.set_view_size(ViewSize::new(20, 80));
    editor.set_migemo(false);
    editor.set_toasts(true);
    editor
}

/// Runs the worker's job in place, as the host's thread would, and takes in its reports.
fn drain(editor: &mut Editor) {
    while let Some(job) = editor.take_isearch_job() {
        let mut reports = Vec::new();
        job.run(|report| reports.push(report));
        for report in reports {
            editor.isearch_reported(report);
        }
    }
}

fn search(editor: &mut Editor, text: &str) {
    editor.isearch_begin(false, false);
    editor.isearch_add(text);
    drain(editor);
}

fn status(editor: &Editor) -> Status {
    let mut status = Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    status
}

/// The card anchor's last row, and the line's cells on `row`.
fn card_at(editor: &Editor, row: usize) -> CellRect {
    let anchor = editor.float_anchor(FloatFamily::Card);
    CellRect {
        row,
        column: anchor.column + 2,
        rows: 1,
        columns: anchor.columns - 4,
    }
}

fn bottom(editor: &Editor) -> usize {
    let anchor = editor.float_anchor(FloatFamily::Card);
    anchor.row + anchor.rows - 1
}

#[test]
fn the_card_shows_isearchs_line_under_toasts_only() {
    let mut editor = editor();
    assert_eq!(editor.search_card(), None, "no search");
    search(&mut editor, "of");
    assert_eq!(
        editor.search_card(),
        Some(card_at(&editor, bottom(&editor)))
    );
    let shown = status(&editor);
    assert_eq!(shown.search, "I-search: of [1/40]");
    assert_eq!(
        shown.echo, shown.search,
        "the echo line, as get-state says, is unchanged"
    );
    editor.set_toasts(false);
    assert_eq!(editor.search_card(), None);
    assert_eq!(status(&editor).search, "");
    editor.set_toasts(true);
    editor.isearch_exit();
    assert_eq!(editor.search_card(), None, "the search ended");
}

#[test]
fn a_message_during_a_search_leaves_the_card_its_line() {
    let mut editor = editor();
    search(&mut editor, "of");
    editor.echo("Mark saved");
    let shown = status(&editor);
    assert_eq!(shown.echo, "Mark saved");
    assert!(shown.echo_is_message());
    assert_eq!(shown.search, "I-search: of [1/40]");
}

#[test]
fn the_card_goes_to_the_top_while_the_cursor_is_on_the_bottom_row() {
    let mut editor = editor();
    let anchor = editor.float_anchor(FloatFamily::Card);
    // The line the anchor's last row shows, the view's top being the buffer's first line.
    let last = anchor.rows;
    search(&mut editor, &format!("line {last} "));
    let shown = editor.search_card().expect("a card");
    let top = anchor.row + usize::from(anchor.row == 0);
    assert_eq!(shown, card_at(&editor, top), "off the match");
    // A row above it leaves the card at the bottom.
    let mut editor = self::editor();
    search(&mut editor, &format!("line {} ", last - 1));
    assert_eq!(
        editor.search_card(),
        Some(card_at(&editor, bottom(&editor)))
    );
}

#[test]
fn query_replaces_question_is_in_the_card() {
    let mut editor = editor();
    editor.replace_begin("file", "text", false).unwrap();
    let shown = status(&editor);
    assert!(editor.search_card().is_some());
    assert!(
        shown.search.contains("file") && shown.search.contains("text"),
        "{shown:?}"
    );
}

#[test]
fn a_composition_and_its_candidates_are_in_the_card() {
    let mut editor = editor();
    search(&mut editor, "of");
    let card = editor.search_card().unwrap();
    let grid = PixelGrid::new(10.0, 20.0);
    let cell = |column| {
        grid.rect(CellRect {
            column,
            columns: 1,
            ..card
        })
    };
    // After `I-search: of`, before the count.
    let at = card.column + "I-search: of".len();
    assert_eq!(editor.cursor_area(grid), Some(cell(at)));
    editor.set_preedit(Some(Preedit::new("か".into(), None)));
    let shown = status(&editor);
    let composed = shown.search_composed.clone().unwrap();
    assert_eq!(&shown.search[composed], "か");
    let mut positions = Vec::new();
    assert_eq!(editor.preedit_layout(grid, &mut positions), Some(cell(at)));
    assert_eq!(positions, [0.0, 20.0]);
}

/// Over a selected page the line is on the page's ask line, its cells the input method's too
/// (ADR 0323, B2e).
#[test]
fn over_a_page_the_card_is_on_its_ask_line() {
    let mut editor = editor();
    let page = editor.add_page_buffer("*web: example.com*");
    editor.show(page);
    search(&mut editor, "x");
    let text = editor.tiled_regions().text;
    let line = CellRect {
        row: text.row + text.rows - 1,
        column: text.column + 2,
        rows: 1,
        columns: text.columns - 4,
    };
    assert_eq!(editor.search_card(), Some(line));
    let said = status(&editor).search;
    assert!(said.contains("I-search: x"), "{said}");
    editor.set_preedit(Some(Preedit::new("日".into(), None)));
    let grid = PixelGrid::new(8.0, 16.0);
    let area = editor.cursor_area(grid).expect("the cell composed at");
    assert_eq!(area.y, grid.rect(line).y);
}

/// On a card too narrow for the line, what was typed shows and the label gives way, saying
/// still that the search fails (ADR 0301, B2e). What the echo line says, as `get-state` gives
/// it, is whole.
#[test]
fn a_narrow_card_shows_what_was_typed_and_that_it_fails() {
    let mut editor = editor();
    editor.isearch_begin(false, true);
    editor.isearch_add("zq");
    drain(&mut editor);
    let whole = "Failing regexp I-search: zq [0/0]";
    for (columns, line) in [
        (40, whole),
        (33, whole),
        // The label is whole while the string has its 8 cells, then cut.
        (32, "Failing regexp I-searc… zq [0/0]"),
        (19, "Failing r… zq [0/0]"),
        (17, "Failing… zq [0/0]"),
        (16, "✕ zq [0/0]"),
        (6, "✕ zq"),
    ] {
        editor.set_frame_size(FrameSize {
            rows: 24,
            columns: columns + 4,
        });
        assert_eq!(editor.search_card().expect("a card").columns, columns);
        assert_eq!(status(&editor).search, line, "{columns}");
        assert_eq!(status(&editor).echo, whole, "{columns}");
    }
    // Of a longer string its end shows, and what is composed after it.
    editor.isearch_add("0123456789abcdef");
    drain(&mut editor);
    editor.set_frame_size(FrameSize {
        rows: 24,
        columns: 23,
    });
    assert_eq!(status(&editor).search, "Failing r… …9abcdef");
    editor.set_preedit(Some(Preedit::new("日".into(), None)));
    let said = status(&editor);
    assert_eq!(said.search, "Failing r… …bcdef日");
    let composed = said.search_composed.expect("where it composes");
    assert_eq!(&said.search[composed], "日");
}

/// The frame has no echo row under toasts, its windows taking it, and one again once the
/// setting goes; a small one has its header longer (ADR 0301, B2).
#[test]
fn under_toasts_the_windows_take_the_echo_row() {
    let mut editor = editor();
    for rows in [1, 2, 3, 24] {
        editor.set_toasts(true);
        editor.set_frame_size(FrameSize { rows, columns: 80 });
        let regions = *editor.frame().regions(editor.tiled().0.id()).unwrap();
        assert_eq!(editor.frame().echo.rows, 0);
        assert_eq!(regions.header.rows, usize::from(rows > 1), "{rows}");
        assert_eq!(regions.text.rows + regions.header.rows, rows);
        let size = editor.window().size();
        assert_eq!(size.rows, regions.text.rows);
        editor.set_toasts(false);
        assert_eq!(editor.frame().size().rows, rows, "as large a frame");
        let echo = editor.frame().echo;
        assert_eq!(
            (echo.row + echo.rows, echo.rows),
            (rows, usize::from(rows > 1))
        );
        if rows > 2 {
            assert_eq!(editor.window().size().rows, size.rows - 1);
        }
    }
}

/// However a frame of split windows shrinks, the selected window has a header for its warnings,
/// as no echo row has them, but in a frame of one row (ADR 0301, B2).
#[test]
fn under_toasts_a_shrunk_split_keeps_the_selected_window_s_header() {
    let mut editor = editor();
    editor.split_window(Way::Down, true).unwrap();
    editor.split_window(Way::Down, true).unwrap();
    for rows in (1..24).rev() {
        editor.set_frame_size(FrameSize { rows, columns: 80 });
        let regions = *editor.frame().regions(editor.tiled().0.id()).unwrap();
        assert_eq!(regions.header.rows, usize::from(rows > 1), "{rows} rows");
        assert!(regions.text.rows > 0, "{rows} rows");
    }
}

#[test]
fn the_card_is_right_above_a_composer_from_it_and_from_its_conversation() {
    let mut editor = editor();
    let host = editor.window().id();
    let buffer = editor.window().buffer();
    let mut draft = Buffer::from_text("*compose: s*", "line one\ntwo\nthree");
    draft.set_mode(Mode::Composer);
    let input = editor.add_buffer(draft);
    editor.set_dock(buffer, DockSlot::Composer, Some(input));
    let composer = editor.dock_window(buffer, DockSlot::Composer).unwrap();
    let float = editor.frame().floated(composer).expect("it floats");
    for selected in [composer, host] {
        editor.select_window(selected);
        search(&mut editor, "line");
        assert_eq!(editor.search_card(), Some(card_at(&editor, float.row - 1)));
        editor.isearch_exit();
    }
}
