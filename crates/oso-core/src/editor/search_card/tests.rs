//! Tests of the search card (ADR 0301, B2b): when it shows, where, what it says while the echo
//! line says something else, and where an input method composes in it.
//!
//! Must not depend on: `command` or `keymap`; these run on the editor alone.

use super::super::{Editor, Status};
use crate::buffer::Buffer;
use crate::display_map::Preedit;
use crate::frame::{CellRect, FloatFamily, PixelGrid};
use crate::window::ViewSize;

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
