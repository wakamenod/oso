//! What a float of oso's lies over is not read (ADR 0182, "Reading"): each test draws a frame as the
//! app does, takes from its panes the cells its floats cover, and checks that no row of the block
//! whose text reaches under one is read of it, and that every other row in view is.
//!
//! Must not depend on: the app; the tests draw an editor's windows.

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use oso_core::buffer::Mode;
use oso_core::frame::{Bound, CellRect, FloatPlace, Percent};
use oso_core::window::DockSlot;
use oso_render::Layer;

use super::super::{is_open_over, lie_over, under};
use super::{KEY, Setup};
use crate::app::draw::over::Over;
use crate::app::draw::{Cells, statuses_into, with_frame};
use crate::app::sessions::hosting::native::permissions::request::float::Floated;
use crate::dispatch::{KeyListEntry, KeyListShown};
use crate::sessions::driver::event::ask::Choices;
use crate::sessions::list::SpaceBands;
use crate::sessions::native::request::float::{Says, float};
use crate::sessions::native::request::picks::Picks;
use crate::sessions::native::request::reading::{READ_AFTER, Row, Under, View};
use crate::sessions::native::tail::Part;
use crate::terminal::hosted::Terminals;

/// Draws a frame of `setup`, which `cells` says more of, and notes what it drew over the text as the
/// app does. The cells the floats among its panes cover.
pub(super) fn floats(setup: &mut Setup, cells: &mut Cells) -> Vec<CellRect> {
    let (terminals, bands) = (Terminals::default(), SpaceBands::default());
    let mut statuses = Vec::new();
    statuses_into(&setup.editor, &mut statuses);
    let shown = (&setup.editor, &terminals, &bands, Some(&setup.natives));
    let covers = with_frame(shown, None, &statuses, cells, |panes| {
        (panes.iter())
            .filter(|pane| pane.layer >= Layer::FLOAT)
            .filter_map(|pane| Some(pane.panel.as_ref()?.cells))
            .collect()
    });
    setup.over.clone_from(&cells.over);
    covers
}

/// A call of `lines` lines, each a row `cells` cells wide, its indent aside, of a window of 30 rows of
/// 80 cells, its start in view.
fn call(lines: usize, cells: usize) -> Setup {
    let lines: Vec<String> = (0..lines)
        .map(|n| format!("{n:02} {}", "x".repeat(cells - 3)))
        .collect();
    let mut setup = Setup::new((30, 80), &lines.join("\n"));
    let window = setup.carrier().unwrap();
    let native = &setup.natives.map[&KEY];
    // A call all in view stays where it is.
    super::head::show(&mut setup.editor, native, window);
    assert_eq!(setup.view(true).rows.first().map(|row| row.start), Some(0));
    setup
}

/// Draws a frame of `setup`, is at it for half a second, and checks that the rows under `what`'s
/// floats, some, are not read, and that the others in view are.
fn check(what: &str, setup: &mut Setup, cells: &mut Cells) {
    let covers = floats(setup, cells);
    assert!(!covers.is_empty(), "{what}: a float shows");
    let window = setup.carrier().unwrap();
    let text = setup.editor.regions(window).unwrap().text;
    let view = setup.view(true);
    let under = |row: &crate::sessions::native::request::reading::Row| {
        covers.iter().any(|cover| {
            (cover.row..cover.row + cover.rows).contains(&(text.row + row.at))
                && cover.column < text.column + row.cells
                && cover.column + cover.columns > text.column
        })
    };
    let covered = view.rows.iter().filter(|row| under(row)).count();
    assert!(
        covered > 0,
        "{what} lies over a row: {covers:?} of {text:?}"
    );
    let rows = view.rows.len();
    setup.seen();
    assert_eq!(
        setup.reading.lines().0,
        rows - covered,
        "{what}: {covered} of {rows} rows under it"
    );
}

#[test]
fn rows_under_the_mark_of_the_rows_below_are_not_read() {
    check("the mark", &mut call(60, 70), &mut Cells::default());
}

/// Cells of a frame that shows the key list after `C-c`.
fn listing() -> Cells {
    let entry = |key: &str| KeyListEntry {
        keys: vec![key.to_owned()],
        name: "send the message".to_owned(),
        more: false,
        group: "Message",
    };
    let list = KeyListShown::of_entries(("C-c", "Message"), ["a", "b", "c"].map(entry).into(), 0);
    let mut cells = Cells::default();
    cells.key_list = Some(Arc::new(list));
    cells
}

/// Cells of a frame under `[ui] messages = "toast"`, and `setup` under it too.
fn toasting(setup: &mut Setup) -> Cells {
    let mut cells = Cells::default();
    cells.looks.toasts = true;
    setup.editor.set_toasts(true);
    cells
}

#[test]
fn nothing_is_read_while_the_key_list_shows() {
    let mut setup = call(15, 70);
    assert_eq!(
        floats(&mut setup, &mut listing()).len(),
        1,
        "the list alone"
    );
    setup.seen();
    assert_eq!(setup.reading.lines().0, 0);
}

#[test]
fn rows_under_a_hidden_drafts_pill_are_not_read() {
    let mut setup = call(60, 70);
    let composer = setup.natives.map[&KEY].composing.buffer.unwrap();
    setup
        .editor
        .set_internal_text(composer, "a draft of some words");
    (setup.editor).set_dock_hidden(setup.transcript, DockSlot::Composer, true);
    check("the pill", &mut setup, &mut Cells::default());
}

/// In the lowest window that shows the line, the rows kept free under the end for a hidden draft's
/// pill are all it has: `y` there shows the block's last row, so that the next one allows the call. Of a
/// call that ends in a blank line, whose break leaves a row under it, the end alone does not show it.
#[test]
fn y_shows_the_last_row_in_a_window_with_no_room_for_it_at_the_end() {
    for ends in ["", "\n\n"] {
        y_shows_the_last_row_of_a_call_that_ends_in(ends);
    }
}

fn y_shows_the_last_row_of_a_call_that_ends_in(ends: &str) {
    let lines: Vec<String> = (0..12).map(|n| format!("{n} a short line")).collect();
    let mut setup = Setup::new((5, 80), &format!("{}{ends}", lines.join("\n")));
    let composer = setup.natives.map[&KEY].composing.buffer.unwrap();
    setup.editor.set_internal_text(composer, "a draft");
    (setup.editor).set_dock_hidden(setup.transcript, DockSlot::Composer, true);
    let window = setup.carrier().unwrap();
    super::head::show(&mut setup.editor, &setup.natives.map[&KEY], window);
    for _ in 0..40 {
        floats(&mut setup, &mut Cells::default());
        setup.seen();
        setup.editor.scroll_view(window, 1);
    }
    assert!(setup.reading.all_read(), "{:?}", setup.reading.unread());
    assert_eq!(setup.reading.allows(), ends.is_empty());
    super::head::end(&mut setup.editor, &setup.natives.map[&KEY], window);
    floats(&mut setup, &mut Cells::default());
    setup.seen();
    assert!(setup.reading.allows());
}

#[test]
fn rows_under_a_toast_are_not_read() {
    let mut setup = call(15, 70);
    let mut cells = toasting(&mut setup);
    setup
        .editor
        .message("Not read yet: wait a moment, then answer");
    assert_eq!(floats(&mut setup, &mut cells).len(), 1, "the toast alone");
    check("a toast", &mut setup, &mut cells);
}

#[test]
fn rows_under_the_search_card_are_not_read() {
    // The mark of the rows below is on its row, right of where this text ends.
    let mut setup = call(60, 30);
    let mut cells = toasting(&mut setup);
    assert!(setup.editor.isearch_begin(false, false));
    assert_eq!(
        floats(&mut setup, &mut cells).len(),
        2,
        "the card and the mark"
    );
    check("the search card", &mut setup, &mut cells);
}

/// A float over the whole frame.
fn whole() -> FloatPlace {
    let whole = Bound {
        max: usize::MAX,
        share: Percent::new(100),
        least: 1,
    };
    FloatPlace::Centred {
        columns: whole,
        rows: whole,
    }
}

/// Opens a list in a float over `setup`'s windows, or the floating terminal.
fn open_float(setup: &mut Setup, terminal: bool) {
    let editor = &mut setup.editor;
    let opened = if terminal {
        let id = editor.add_terminal_buffer("*float-terminal*");
        editor.open_terminal_float(id, whole())
    } else {
        let id = editor.add_internal_buffer("*list*", Mode::Fundamental);
        editor.open_buffer_float(id, whole())
    };
    opened.unwrap();
}

#[test]
fn nothing_is_read_under_a_buffer_float_or_the_floating_terminal() {
    for terminal in [false, true] {
        let mut setup = call(15, 70);
        open_float(&mut setup, terminal);
        setup.seen();
        assert_eq!(setup.reading.lines().0, 0, "terminal: {terminal}");
    }
}

/// The time before a float opened or the key list showed does not count on once it went: what it lay
/// over is in view for half a second after, from the frame that shows it.
#[test]
fn the_wait_starts_again_once_a_float_or_the_key_list_went() {
    for listed in [false, true] {
        let mut setup = call(15, 70);
        floats(&mut setup, &mut Cells::default());
        let (start, short) = (setup.now, READ_AFTER - Duration::from_millis(1));
        let look = |setup: &mut Setup, presented, after| {
            let view = setup.view(true);
            setup.reading.look(&view, presented, start + after);
            setup.reading.lines().0
        };
        assert_eq!(look(&mut setup, true, Duration::ZERO), 0);
        // All but a millisecond of the wait is over as it opens, and it stays for long.
        if listed {
            floats(&mut setup, &mut listing());
        } else {
            open_float(&mut setup, false);
        }
        assert_eq!(look(&mut setup, true, short), 0);
        assert_eq!(
            look(&mut setup, true, READ_AFTER * 4),
            0,
            "listed: {listed}"
        );
        setup.editor.close_buffer_float();
        floats(&mut setup, &mut Cells::default());
        // Not from before a frame without it was presented, and then for the whole wait.
        assert_eq!(look(&mut setup, false, READ_AFTER * 5), 0);
        assert_eq!(look(&mut setup, true, READ_AFTER * 6), 0);
        assert_eq!(look(&mut setup, false, READ_AFTER * 6 + short), 0);
        assert_eq!(
            look(&mut setup, false, READ_AFTER * 7),
            15,
            "listed: {listed}"
        );
    }
}

/// What was read stays read as the key list or a message comes over it, and is allowed with no new
/// wait by the key that ends them: their frame is the last one drawn then.
#[test]
fn what_was_read_is_allowed_under_the_key_list_and_under_a_message() {
    let mut setup = call(15, 70);
    floats(&mut setup, &mut Cells::default());
    setup.seen();
    assert!(setup.reading.allows());
    let mut cells = toasting(&mut setup);
    setup
        .editor
        .message("Saved notes.md, and one more file beside it");
    for cells in [&mut listing(), &mut cells, &mut Cells::default()] {
        floats(&mut setup, cells);
        for presented in [true, false] {
            let view = setup.view(true);
            setup.reading.look(&view, presented, setup.now);
            assert!(setup.reading.allows());
        }
    }
}

/// What a message lies over is read once the message went, half a second after, with no scrolling:
/// until then it counts as about to be, and the next key finds it so.
#[test]
fn what_a_message_lay_over_is_read_once_it_went() {
    let mut setup = call(15, 70);
    let mut cells = toasting(&mut setup);
    setup
        .editor
        .message("Not read yet: wait a moment, then answer");
    floats(&mut setup, &mut cells);
    setup.seen();
    let (reading, all) = (&setup.reading, 15);
    assert!(reading.lines().0 < all && !reading.allows());
    assert!(reading.unread_under_a_message() && reading.unread_in_view());
    setup.editor.clear_echo();
    floats(&mut setup, &mut cells);
    setup.seen();
    assert!(!setup.reading.unread_under_a_message());
    assert!(setup.reading.allows());
}

/// Whatever lies over the rows, in a window of any size that shows the line, with a draft hidden,
/// tall or none, a call can be read to its end and allowed by pressing `y` again and again: each time what is
/// left to read is brought to where it can be read, or waits half a second for it.
#[test]
fn a_call_can_be_read_to_its_end_in_a_window_of_any_size() {
    let tall = "a\nb\nc\nd\ne\nf\ng\nh";
    let mut smallest = None;
    for rows in 3..16 {
        for columns in [20, 24, 30, 46, 80] {
            for (draft, hidden, cells) in [
                ("", false, 50),
                ("", false, 9),
                ("a draft", true, 50),
                ("a draft", true, 9),
                (tall, false, 50),
                (tall, false, 9),
            ] {
                let lines: Vec<String> = (0..12)
                    .map(|n| format!("{n} {}", "x".repeat(cells)))
                    .collect();
                let mut setup = Setup::new((rows, columns), &lines.join("\n"));
                let composer = setup.natives.map[&KEY].composing.buffer.unwrap();
                setup.editor.set_internal_text(composer, draft);
                (setup.editor).set_dock_hidden(setup.transcript, DockSlot::Composer, hidden);
                let Some(window) = setup.carrier().filter(|_| setup.view(true).wraps) else {
                    continue;
                };
                let what =
                    format!("{rows} rows of {columns}, draft {draft:?}, hidden: {hidden}, {cells}");
                smallest = smallest.or(Some((rows, columns)));
                let native = &setup.natives.map[&KEY];
                super::head::show(&mut setup.editor, native, window);
                let body = native.part_place(Part::Body).start;
                let mut cells = toasting(&mut setup);
                let mut pressed = 0;
                loop {
                    floats(&mut setup, &mut cells);
                    setup.seen();
                    // `y`: the message the last one left goes, and the frame with it was the last.
                    setup.editor.clear_echo();
                    if setup.reading.allows() {
                        break;
                    }
                    let native = &setup.natives.map[&KEY];
                    let reading = &setup.reading;
                    match reading.unread() {
                        Some(_) if reading.unread_in_view() => {
                            assert!(reading.unread_under_a_message(), "{what}");
                        }
                        Some(at) => {
                            let first = super::head::first(native);
                            let at = if at == 0 { first } else { body + at };
                            super::head::show_at(&mut setup.editor, window, at);
                            setup
                                .editor
                                .message("Not allowed: here is what was not read");
                        }
                        None => {
                            super::head::end(&mut setup.editor, native, window);
                            setup.editor.message("Not allowed: here is its end");
                        }
                    }
                    pressed += 1;
                    let (read, of) = setup.reading.lines();
                    assert!(
                        pressed < 200,
                        "{what}: {read} of {of} read, {:?}",
                        setup.over
                    );
                }
            }
        }
    }
    assert!(smallest.is_some_and(|(rows, _)| rows < 8), "{smallest:?}");
}

/// A call's questions in their float: a row a message or the key list lies over is not read, as the
/// same answer says of a call's rows.
#[test]
fn questions_under_a_message_or_the_key_list_are_not_read() {
    let question = Choices {
        question: "What should happen to a row with a bad date, which the loader skips now?".into(),
        header: String::new(),
        options: vec![("Stop and say which row".into(), String::new())],
        multi: false,
        others: Vec::new(),
    };
    for listed in [false, true] {
        let mut setup = call(15, 70);
        let mut cells = toasting(&mut setup);
        let id = (setup.editor).add_internal_buffer("*questions: s*", Mode::Questions);
        setup.editor.open_request_float(id, whole()).unwrap();
        let inner = setup.editor.buffer_float_layout().unwrap().inner;
        let says = Says { unread: true };
        let written = float(&Picks::new(vec![question.clone()]), says, inner.columns);
        setup.editor.set_internal_text(id, &written.shown.text);
        let rows = written.rows_of(0).len();
        let mut floated = Floated::default();
        floated.wrote(says, inner.columns, written);
        if listed {
            floats(&mut setup, &mut listing());
        } else {
            setup
                .editor
                .message("Not all of them were read: scroll to the ones below");
            floats(&mut setup, &mut cells);
        }
        let mut look = |setup: &Setup| {
            floated.look((0, rows), 1, |at, cells| {
                under(&setup.over, (inner.row + at, inner.column, cells), true).is_some()
            })
        };
        assert!(!look(&setup), "listed: {listed}, {:?}", setup.over);
        setup.editor.clear_echo();
        floats(&mut setup, &mut cells);
        assert!(look(&setup), "{:?}", setup.over);
    }
}

/// A row is under what reaches its text, not what is beside it or on another row; and a buffer float
/// is over the mark and the pill, so that they lie over no row of it.
#[test]
fn a_row_is_under_what_reaches_its_text() {
    let cells = CellRect {
        row: 4,
        column: 10,
        rows: 1,
        columns: 5,
    };
    let of = |over: Over, row, cells, floating| under(&[over], (row, 2, cells), floating);
    for (over, float) in [
        (Over::Below(cells), None),
        (Over::Pill(cells), None),
        (Over::Toast(cells), Some(Under::Message)),
        (Over::SearchCard(cells), Some(Under::Float)),
    ] {
        assert!(of(over, 4, 9, false).is_some(), "{over:?}");
        assert_eq!(of(over, 4, 9, true), float, "{over:?}");
        assert_eq!(of(over, 4, 8, false), None, "{over:?} ends beside it");
        assert_eq!(of(over, 3, 30, false), None, "{over:?} is below it");
        assert_eq!(of(over, 5, 30, false), None, "{over:?} is above it");
    }
    assert_eq!(of(Over::KeyList, 0, 1, true), Some(Under::KeyList));
}

/// A row below a picture may lie across two rows of cells: what is on either lies over it.
#[test]
fn a_row_across_two_rows_of_cells_is_under_what_is_on_either() {
    let text = CellRect {
        row: 1,
        column: 2,
        rows: 20,
        columns: 60,
    };
    let row = |at| Row {
        start: at,
        end: at + 1,
        at,
        cells: 30,
        under: None,
    };
    for (across, expected) in [(false, 5), (true, 4)] {
        let mut view = View {
            across,
            rows: (0..10).map(row).collect(),
            ..View::default()
        };
        let cover = CellRect {
            row: 6,
            column: 10,
            rows: 1,
            columns: 4,
        };
        lie_over(&mut view, Some(text), &[Over::Below(cover)]);
        let under = |row: &&Row| row.under.is_some();
        let first = view.rows.iter().find(under).map(|row| row.at);
        assert_eq!(first, Some(expected), "{across}");
        let count = view.rows.iter().filter(under).count();
        assert_eq!(count, 1 + usize::from(across), "the cover's row of cells");
    }
}

/// What takes the keys is over a call's questions too; their own float is not, as it is over a call's
/// rows.
#[test]
fn a_prompt_is_open_over_a_calls_questions_and_their_float_over_its_rows() {
    let mut setup = call(15, 70);
    let open = |setup: &Setup| [false, true].map(|floating| is_open_over(&setup.editor, floating));
    assert_eq!(open(&setup), [false, false]);
    let id = (setup.editor).add_internal_buffer("*questions: s*", Mode::Questions);
    setup.editor.open_request_float(id, whole()).unwrap();
    assert_eq!(open(&setup), [true, false]);
    let kind = oso_core::minibuffer::Kind::Text { history: None };
    setup.editor.open_prompt("Say: ", kind).unwrap();
    assert_eq!(open(&setup), [true, true]);
}

/// How the reading knows of what a file of the drawing puts over the windows' text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Known {
    /// It takes the keys: the editor or the dispatcher says that it is open.
    Open,
    /// The frame notes its cells, or that it shows.
    Noted,
    /// The composer's own float, which the rows in view end above.
    Composer,
    /// It is drawn in a float that takes the keys, over a page's window, or over no text.
    Elsewhere,
}

/// Every file of the drawing that makes a panel or draws in a layer over the windows' text, how many
/// panels it makes, and how the reading knows of them.
const OVER_THE_TEXT: &[(&str, usize, Known)] = &[
    // The search card.
    ("draw/echo.rs", 1, Known::Noted),
    // The words on a float's edge.
    ("draw/edges.rs", 0, Known::Elsewhere),
    // A prompt's, its preview and its calendar.
    ("draw/float.rs", 1, Known::Open),
    ("draw/float/buffer.rs", 1, Known::Open),
    ("draw/float/calendar.rs", 0, Known::Elsewhere),
    ("draw/float/hover.rs", 1, Known::Open),
    // The picture viewer, a buffer float.
    ("draw/float/picture.rs", 0, Known::Open),
    // The completion popup at point.
    ("draw/float/popup.rs", 1, Known::Open),
    ("draw/float/preview.rs", 0, Known::Elsewhere),
    ("draw/key_list.rs", 1, Known::Noted),
    ("draw/menu.rs", 1, Known::Open),
    // A web page's view, over its own window.
    ("draw/pages.rs", 0, Known::Elsewhere),
    // A query-replace's keys, in the search card or on the echo row.
    ("draw/replace_keys.rs", 0, Known::Elsewhere),
    ("draw/tiled/composer.rs", 1, Known::Composer),
    ("draw/tiled/composer/below.rs", 1, Known::Noted),
    ("draw/tiled/composer/pill.rs", 1, Known::Noted),
    // Over the header's row.
    ("draw/tiled/header.rs", 0, Known::Elsewhere),
    // A message's toast and the keys tell.
    ("draw/toast.rs", 1, Known::Noted),
];

/// Nothing new is drawn over the windows' text before someone said here how the reading knows of it:
/// a call's rows under it would count as read.
#[test]
fn every_float_of_the_drawing_is_known_to_the_reading() {
    let mut found = Vec::new();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/app/draw");
    let mut left = vec![root.clone(), root.with_extension("rs")];
    while let Some(path) = left.pop() {
        if path.is_dir() {
            left.extend(
                fs::read_dir(path)
                    .unwrap()
                    .map(|entry| entry.unwrap().path()),
            );
            continue;
        }
        // Git may check it out with CRLF on Windows.
        let text = fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
        let code = text.split("\n#[cfg(test)]\nmod tests {").next().unwrap();
        let panels = code.matches("Panel {").count();
        let layers = ["Layer::FLOAT", "Layer(", "PANEL"];
        if path.ends_with("tests.rs") || (panels == 0 && !layers.iter().any(|l| code.contains(l))) {
            continue;
        }
        let name = path.strip_prefix(root.parent().unwrap()).unwrap();
        found.push((name.to_str().unwrap().replace('\\', "/"), panels));
    }
    found.sort();
    let known: Vec<_> = (OVER_THE_TEXT.iter())
        .map(|&(file, panels, _)| (file.to_owned(), panels))
        .collect();
    assert_eq!(found, known);
    // As many as the frame notes: the key list, the mark, the pill, the toast and the card.
    let noted = (OVER_THE_TEXT.iter()).filter(|(.., known)| *known == Known::Noted);
    assert_eq!(noted.count(), 5);
}
