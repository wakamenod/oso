//! The toast's place, its rows and its panes (ADR 0301, B1).
//!
//! Must not depend on: key presses or commands; these read what a frame draws.

use oso_core::buffer::Buffer;
use oso_core::editor::Editor;
use oso_core::frame::{CellRect, FrameSize};
use oso_render::{Face, MarkedLines, PaneContent, PaneId};

use super::place::{Place, Room};
use super::{TOAST_PANES, Toast, Width, beside_card};
use crate::app::draw::echo::{ABOUT, ECHO};
use crate::app::draw::{Cells, statuses_into, with_panes};

mod boxed;

/// An anchor of 20 rows of 80 columns under a header row.
const ANCHOR: CellRect = CellRect {
    row: 1,
    column: 0,
    rows: 20,
    columns: 80,
};

fn placed(text: &str, taken: usize, cursor: Option<CellRect>) -> Toast {
    Toast::placed_at(ANCHOR, (text, taken), cursor, Place::TopRight).expect("room for it")
}

/// Its rows' text.
fn rows<'a>(toast: &Toast, text: &'a str) -> Vec<&'a str> {
    toast.rows[..toast.count]
        .iter()
        .map(|row| &text[row.clone()])
        .collect()
}

#[test]
fn a_short_message_sits_at_the_top_right_a_column_in() {
    let toast = placed("Saved a.txt", 0, None);
    assert_eq!(
        toast.outer,
        CellRect {
            row: 1,
            column: 79 - 13,
            rows: 1,
            columns: 13,
        }
    );
    assert_eq!(
        toast.inner,
        CellRect {
            column: 67,
            columns: 11,
            ..toast.outer
        }
    );
    assert!(!toast.cut);
}

#[test]
fn on_the_frames_top_row_it_floats_a_row_lower() {
    let top = CellRect { row: 0, ..ANCHOR };
    let toast = Toast::placed_at(top, ("Saved a.txt", 0), None, Place::TopRight).unwrap();
    assert_eq!(toast.outer.row, 1);
    let one = CellRect { rows: 1, ..top };
    let toast = Toast::placed_at(one, ("Saved a.txt", 0), None, Place::TopRight).unwrap();
    assert_eq!(toast.outer.row, 0, "no row to spare");
}

#[test]
fn it_goes_to_the_bottom_right_while_the_cursor_is_under_it() {
    let cursor = CellRect {
        row: 1,
        column: 70,
        rows: 1,
        columns: 1,
    };
    let toast = placed("Saved a.txt", 0, Some(cursor));
    assert_eq!(toast.outer.row, 20, "the anchor's last row");
    let elsewhere = CellRect {
        column: 10,
        ..cursor
    };
    assert_eq!(placed("Saved a.txt", 0, Some(elsewhere)).outer.row, 1);
}

#[test]
fn a_long_message_wraps_after_a_space_into_half_the_columns() {
    let text = "one two three four five six seven eight nine ten eleven";
    let toast = placed(text, 0, None);
    // Half of 80 columns, less a column of padding a side.
    assert!(toast.inner.columns <= 38, "{:?}", toast.inner);
    assert_eq!(
        rows(&toast, text),
        [
            "one two three four five six seven ",
            "eight nine ten eleven"
        ]
    );
    assert_eq!(toast.outer.rows, 2);
    assert!(!toast.cut);
}

#[test]
fn past_two_rows_it_is_cut_and_keeps_a_cell_for_the_mark_of_the_cut() {
    let text = "word ".repeat(40);
    let toast = placed(&text, 0, None);
    assert_eq!(toast.count, 2);
    assert!(toast.cut);
    let last = rows(&toast, &text)[1];
    assert!(last.len() < 38, "{last:?}");
    assert!(toast.inner.columns <= 38);
}

/// In an anchor of one row, as a window of two has, a message of two rows is cut to one with
/// `…`, as there is no echo row to say it (ADR 0301, B2e).
#[test]
fn an_anchor_of_one_row_cuts_the_message_to_it() {
    let one = CellRect { rows: 1, ..ANCHOR };
    let text = "one two three four five six seven eight nine ten eleven";
    let toast = Toast::placed_at(one, (text, 2), None, Place::TopRight).unwrap();
    assert_eq!((toast.outer.row, toast.count, toast.cut), (1, 1, true));
    assert!(rows(&toast, text)[0].starts_with("one two three four five"));
    assert!(toast.inner.columns <= 38);
    let spans = toast.spans(text, "");
    let said: String = spans.lines()[0].iter().map(|span| span.text).collect();
    assert!(said.ends_with('…'), "{said}");
    let none = CellRect { rows: 0, ..ANCHOR };
    assert!(Toast::placed_at(none, (text, 0), None, Place::TopRight).is_none());
}

#[test]
fn an_errors_mark_takes_cells_on_the_first_row() {
    let text = "x".repeat(36);
    let toast = placed(&text, 2, None);
    // The mark's 2 cells and 36 fill the 38 a row holds; one more wraps.
    assert_eq!(toast.count, 1);
    assert_eq!(toast.inner.columns, 38);
    let longer = "x".repeat(37);
    assert_eq!(placed(&longer, 2, None).count, 2);
}

/// What a notice that names a site counts on (`browser::sites`): a word is whole on one of the
/// two rows, a cell left after it, if it fits a row and what is before it fits the first; as
/// oso's own words, which take half where two rows of 40% do not hold them, too.
#[test]
fn a_word_that_fits_a_row_is_whole_where_what_is_before_it_fits_the_first() {
    for (columns, width) in
        (20..100).flat_map(|columns| [(columns, Width::Half), (columns, Width::Own)])
    {
        let anchor = CellRect { columns, ..ANCHOR };
        let cells = Room::on_grid(anchor).half;
        for before in ["Opened ", "Could not open ", "Opened a window from "] {
            for site in 1..cells {
                if before.len() > cells {
                    continue;
                }
                let text = format!(
                    "{before}{} and more words, past the end of it",
                    "s".repeat(site)
                );
                let toast = Toast::placed(anchor, (&text, 0, width), None, None).unwrap();
                let whole = "s".repeat(site);
                assert!(
                    rows(&toast, &text).iter().any(|row| row.contains(&whole)),
                    "{columns} {width:?} {before}{site}"
                );
            }
        }
    }
}

#[test]
fn a_narrow_anchor_gives_it_all_but_a_column() {
    let narrow = CellRect {
        columns: 20,
        ..ANCHOR
    };
    let toast = Toast::placed_at(
        narrow,
        ("a message of some length", 0),
        None,
        Place::TopRight,
    )
    .unwrap();
    assert!(toast.outer.columns <= 19, "{:?}", toast.outer);
    assert!(toast.outer.column >= narrow.column);
}

/// The toast's text and its panel's edge, and the echo row's text, as a frame draws them.
fn drawn(editor: &Editor, toasts: bool) -> (Option<(String, Face)>, String) {
    drawn_after(editor, toasts, "")
}

/// As [`drawn`], after a prefix key that is for `words`.
fn drawn_after(editor: &Editor, toasts: bool, words: &str) -> (Option<(String, Face)>, String) {
    let mut statuses = Vec::new();
    statuses_into(editor, &mut statuses);
    let mut cells = Cells::default();
    cells.looks.toasts = toasts;
    cells.prefix_words = words.to_owned();
    with_panes(editor, &statuses, &mut cells, |panes| {
        let text = |id| {
            let pane = panes.iter().find(|pane| pane.id == id)?;
            let (PaneContent::Lines(lines) | PaneContent::MarkedLines(MarkedLines { lines, .. })) =
                &pane.content
            else {
                panic!("lines");
            };
            Some(
                lines
                    .iter()
                    .flat_map(|line| line.iter().map(|span| span.text))
                    .collect::<String>(),
            )
        };
        let edge = (panes.iter())
            .find(|pane| pane.id.0 == TOAST_PANES)
            .and_then(|pane| pane.panel.as_ref())
            .map(|panel| panel.edge);
        let toast = text(oso_render::PaneId(TOAST_PANES + 1)).zip(edge);
        (toast, text(ECHO).unwrap_or_default())
    })
}

/// The marks the pane `id` draws as images, each its row and span, under toasts if `toasts`
/// and with `[ui] marks = "text"` if `as_text`; `None` where the pane is not drawn.
fn image_marks(
    editor: &Editor,
    (toasts, as_text): (bool, bool),
    id: PaneId,
) -> Option<Vec<(usize, usize)>> {
    let mut statuses = Vec::new();
    statuses_into(editor, &mut statuses);
    let mut cells = Cells::default();
    cells.looks.toasts = toasts;
    cells.looks.marks_as_text = as_text;
    with_panes(editor, &statuses, &mut cells, |panes| {
        let pane = panes.iter().find(|pane| pane.id == id)?;
        Some(match &pane.content {
            PaneContent::MarkedLines(marked) => marked.marks.to_vec(),
            _ => Vec::new(),
        })
    })
}

fn editor() -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.txt", "one\ntwo\n"));
    editor.set_frame_size(FrameSize {
        rows: 24,
        columns: 80,
    });
    editor
}

#[test]
fn a_message_shows_as_a_toast_and_leaves_the_echo_row_under_toasts_only() {
    let mut editor = editor();
    editor.message("Saved a.txt");
    assert_eq!(
        drawn(&editor, true),
        (
            Some(("Saved a.txt".to_owned(), Face::FloatEdge)),
            String::new()
        )
    );
    assert_eq!(drawn(&editor, false), (None, "Saved a.txt".to_owned()));
}

#[test]
fn an_errors_toast_has_its_mark_and_the_error_edge() {
    let mut editor = editor();
    editor.error("C-x C-z is undefined");
    assert_eq!(
        drawn(&editor, true).0,
        Some(("✕  C-x C-z is undefined".to_owned(), Face::EchoError))
    );
}

#[test]
fn keys_in_progress_show_in_the_keys_tell_under_toasts_only() {
    let mut editor = editor();
    editor.message("Saved a.txt");
    editor.set_keys_in_progress("C-x-");
    assert_eq!(
        drawn(&editor, true),
        (Some(("C-x-".to_owned(), Face::FloatEdge)), String::new())
    );
    assert_eq!(drawn(&editor, false), (None, "C-x-".to_owned()));
}

/// Its keys are bold, and stay so as it fades, as the toast keeps their face (ADR 0354); a
/// message's words are not.
#[test]
fn the_keys_tell_has_its_keys_in_bold() {
    let mut editor = editor();
    let face = |editor: &Editor| {
        let mut statuses = Vec::new();
        statuses_into(editor, &mut statuses);
        let mut cells = Cells::default();
        cells.looks.toasts = true;
        let status = &statuses[0].1;
        let toast = Toast::of(editor, status, &cells, false).expect("a toast");
        toast.clone().spans(&status.echo, "").rows[0][1].face
    };
    editor.set_keys_in_progress("C-x-");
    assert_eq!(face(&editor), Face::OrgStrong);
    editor.set_keys_in_progress("");
    editor.error("C-x C-z is undefined");
    assert_eq!(face(&editor), Face::Text);
}

/// What the prefix is for comes after its keys, whole or not at all, in the toast and on the echo
/// row; an undo's progress and a message have no such words (ADR 0301).
#[test]
fn what_a_prefix_is_for_comes_after_its_keys_where_the_row_holds_it() {
    let mut editor = editor();
    let words = "Files, buffers, windows";
    let said = |editor: &Editor, words: &str| {
        let toast = drawn_after(editor, true, words).0.map(|(text, _)| text);
        (
            toast.unwrap_or_default(),
            drawn_after(editor, false, words).1,
        )
    };
    let both = |text: &str| (text.to_owned(), text.to_owned());
    editor.set_keys_in_progress("C-u 5 C-x-");
    let whole = "C-u 5 C-x-  Files, buffers, windows";
    assert_eq!(said(&editor, words), both(whole));
    assert_eq!(said(&editor, ""), both("C-u 5 C-x-"));
    // Past half the window, up to a column in from each side; the echo row holds all 80.
    let longer = |cells: usize| "w".repeat(cells - "C-u 5 C-x-  ".len());
    let fits = longer(76);
    assert_eq!(said(&editor, &fits), both(&format!("C-u 5 C-x-  {fits}")));
    let row = longer(77);
    let alone = "C-u 5 C-x-".to_owned();
    assert_eq!(
        said(&editor, &row),
        (alone.clone(), format!("C-u 5 C-x-  {row}"))
    );
    assert_eq!(said(&editor, &longer(81)), (alone.clone(), alone));
    editor.set_keys_in_progress("");
    editor.echo_as_tell("Undo: 40%");
    assert_eq!(said(&editor, words), both("Undo: 40%"));
    editor.message("Saved a.txt");
    assert_eq!(said(&editor, words), both("Saved a.txt"));
}

/// Its panel is as wide as the keys and the words, from the same column, and the words are quiet.
#[test]
fn the_keys_tell_grows_to_the_right_for_what_its_prefix_is_for() {
    let alone = keys_tell("C-x-", None);
    let toast = alone.clone().with_about("  Files");
    assert_eq!(
        toast.outer,
        CellRect {
            columns: 13,
            ..alone.outer
        }
    );
    let spans = toast.spans("C-x-", "  Files");
    assert_eq!(
        (spans.rows[0][2].text, spans.rows[0][2].face),
        ("  Files", ABOUT)
    );
    let message = placed("Saved a.txt", 0, None);
    assert_eq!(message.clone().with_about("  Files"), message);
    // The most used prefix has its words in half of a small frame, where half of that is less.
    let split = CellRect {
        columns: 48,
        ..ANCHOR
    };
    let words = "  Files, buffers, windows";
    let tell = |anchor| Toast::placed_at(anchor, ("C-x-", 0), None, Place::BottomLeft).unwrap();
    assert_eq!(tell(split).with_about(words).outer.columns, 31);
    let least = |columns| CellRect { columns, ..split };
    assert_eq!(tell(least(33)).with_about(words).outer.columns, 31);
    assert_eq!(tell(least(32)).with_about(words), tell(least(32)));
}

#[test]
fn isearchs_line_stays_on_the_echo_row() {
    let mut editor = editor();
    editor.isearch_begin(false, false);
    editor.isearch_add("two");
    let (toast, row) = drawn(&editor, true);
    assert_eq!(toast, None);
    assert!(row.contains("two"), "{row:?}");
}

/// The keys tell of `text` in [`ANCHOR`], with `cursor`.
fn keys_tell(text: &str, cursor: Option<CellRect>) -> Toast {
    Toast::placed_at(ANCHOR, (text, 0), cursor, Place::BottomLeft).expect("room")
}

#[test]
fn the_keys_tell_sits_at_the_bottom_left_a_column_in() {
    let tell = keys_tell("C-x-", None);
    assert_eq!(
        tell.outer,
        CellRect {
            row: 20,
            column: 1,
            rows: 1,
            columns: 6,
        }
    );
    assert_eq!(tell.inner.column, 2);
}

/// The key list's title row says the keys typed, so the tell of them goes while it shows; a
/// message's toast stays (ADR 0117, ADR 0301).
#[test]
fn the_keys_tell_gives_way_to_the_key_list() {
    let mut editor = editor();
    let mut cells = Cells::default();
    cells.looks.toasts = true;
    let toast = |editor: &Editor, cells: &Cells, listed| {
        let mut statuses = Vec::new();
        statuses_into(editor, &mut statuses);
        Toast::of(editor, &statuses[0].1, cells, listed).is_some()
    };
    editor.set_keys_in_progress("C-x-");
    assert!(toast(&editor, &cells, false));
    assert!(!toast(&editor, &cells, true));
    editor.set_keys_in_progress("");
    editor.message("Saved a.txt");
    assert!(toast(&editor, &cells, true));
}

#[test]
fn the_keys_tell_goes_to_the_top_left_while_the_cursors_row_is_under_it() {
    let cursor = CellRect {
        row: 20,
        column: 3,
        rows: 1,
        columns: 1,
    };
    assert_eq!(keys_tell("C-x-", Some(cursor)).outer.row, 1);
    // At the line's start, left of its panel, and far right of it, the row is what counts.
    for column in [0, 60] {
        let on_the_row = CellRect { column, ..cursor };
        assert_eq!(keys_tell("C-x-", Some(on_the_row)).outer.row, 1);
    }
    let elsewhere = CellRect { row: 19, ..cursor };
    assert_eq!(keys_tell("C-x-", Some(elsewhere)).outer.row, 20);
}

#[test]
fn a_jumps_line_shows_where_a_message_does() {
    let mut editor = editor();
    assert!(editor.jump_begin(oso_core::jump::Kind::LineStart, false));
    let mut statuses = Vec::new();
    statuses_into(&editor, &mut statuses);
    let mut cells = Cells::default();
    cells.looks.toasts = true;
    let status = &statuses[0].1;
    let toast = Toast::of(&editor, status, &cells, false).expect("a toast");
    let right = ANCHOR.column + ANCHOR.columns - 1;
    assert_eq!(
        toast.outer.column + toast.outer.columns,
        right,
        "at the right"
    );
    assert!(!toast.error);
    assert_eq!(drawn(&editor, true).1, "", "off the echo row");
}

/// An error's mark is drawn as a circle with "!", in a toast and on the echo row, but with
/// `[ui] marks = "text"`; a plain message has none (ADR 0301, A2).
#[test]
fn an_errors_mark_is_an_image_unless_marks_are_text() {
    let toast = PaneId(TOAST_PANES + 1);
    let mut editor = editor();
    editor.error("C-x C-z is undefined");
    assert_eq!(
        image_marks(&editor, (true, false), toast),
        Some(vec![(0, 0)])
    );
    assert_eq!(image_marks(&editor, (true, true), toast), Some(vec![]));
    assert_eq!(image_marks(&editor, (true, false), ECHO), Some(vec![]));
    assert_eq!(
        image_marks(&editor, (false, false), ECHO),
        Some(vec![(0, 1)])
    );
    assert_eq!(image_marks(&editor, (false, true), ECHO), Some(vec![]));
    editor.message("Saved a.txt");
    assert_eq!(image_marks(&editor, (true, false), toast), Some(vec![]));
    assert_eq!(image_marks(&editor, (false, false), ECHO), Some(vec![]));
}

#[test]
fn toasts_stay_off_the_search_cards_row() {
    let card = |row| CellRect {
        row,
        column: ANCHOR.column + 2,
        rows: 1,
        columns: ANCHOR.columns - 4,
    };
    let last = ANCHOR.row + ANCHOR.rows - 1;
    assert_eq!(beside_card(ANCHOR, None), ANCHOR);
    // A card at the bottom: the keys tell sits on it.
    let above = beside_card(ANCHOR, Some(card(last)));
    assert_eq!((above.row, above.rows), (ANCHOR.row, ANCHOR.rows - 1));
    // A card at the top: a message's toast goes below it.
    let below = beside_card(ANCHOR, Some(card(ANCHOR.row)));
    assert_eq!((below.row, below.rows), (ANCHOR.row + 1, ANCHOR.rows - 1));
}

/// An editor under toasts and cards, whose windows have headers.
fn with_headers() -> Editor {
    let mut editor = editor();
    editor.set_pixel_grid(oso_core::frame::PixelGrid::new(10.0, 20.0));
    editor.set_cards(Some(oso_core::frame::Cards {
        gap: 12,
        padding: 8,
        sides: 8,
    }));
    editor.set_surface(1000, 800);
    editor.set_window_line(oso_core::frame::WindowLine::Header);
    editor.set_toasts(true);
    editor
}

/// The toast's text and the selected window's header's, as a frame draws them, `over` if the
/// done word's while is over.
fn toast_and_header(editor: &Editor, over: bool) -> (Option<String>, String) {
    use crate::app::draw::tiled::{Part, pane_id};
    let mut statuses = Vec::new();
    statuses_into(editor, &mut statuses);
    let mut cells = Cells::default();
    cells.looks.toasts = true;
    cells.looks.done_over = over;
    let header = pane_id(editor.tiled().0.id(), Part::Modeline);
    with_panes(editor, &statuses, &mut cells, |panes| {
        let text = |id| {
            let pane = panes.iter().find(|pane| pane.id == id)?;
            let (PaneContent::Lines(lines) | PaneContent::MarkedLines(MarkedLines { lines, .. })) =
                &pane.content
            else {
                panic!("lines");
            };
            Some(
                (lines.iter())
                    .flat_map(|line| line.iter().map(|span| span.text))
                    .collect::<String>(),
            )
        };
        let toast = text(PaneId(TOAST_PANES + 1));
        (toast, text(header).unwrap_or_default())
    })
}

/// A done word shows in the header and makes no toast, and once its while is over it shows
/// nowhere; a message is a toast as before (ADR 0301, as amended).
#[test]
fn a_done_word_shows_in_the_header_not_as_a_toast() {
    let mut editor = with_headers();
    editor.done("Mark set");
    let (toast, header) = toast_and_header(&editor, false);
    assert_eq!(toast, None);
    assert!(header.contains(" Mark set  "), "{header:?}");
    let (toast, header) = toast_and_header(&editor, true);
    assert_eq!(toast, None, "its while is over");
    assert!(!header.contains("Mark set"), "{header:?}");
    editor.message("Mark set");
    let (toast, header) = toast_and_header(&editor, true);
    assert_eq!(toast.as_deref(), Some("Mark set"), "a message is as before");
    assert!(!header.contains("Mark set"), "{header:?}");
}

/// A done word the header has no room for is a toast, until its while is over.
#[test]
fn a_done_word_the_header_cannot_hold_is_a_toast() {
    let mut editor = with_headers();
    editor.done(format!("Mark set {}", "x".repeat(120)));
    let (toast, header) = toast_and_header(&editor, false);
    assert!(toast.is_some_and(|toast| toast.starts_with("Mark set")));
    assert!(!header.contains("Mark set"), "{header:?}");
    assert_eq!(toast_and_header(&editor, true).0, None);
}
