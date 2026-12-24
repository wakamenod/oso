//! Tests of a peek (ADR 0263): it shows what a tiled window of its size scrolled to its line
//! shows, with no cursor's line marked, wrapped at its width, with folds, past the end and at
//! the largest size an agent may ask for.
//!
//! Must not depend on: the host's window, threads or I/O.

use std::ops::Range;

use super::super::test_buffers::secret_buffer;
use super::super::wrap_tests::settle;
use super::*;
use crate::buffer::{Buffer, Mode, ServerMark};
use crate::diagnostic::{Diagnostics, New, Severity, Tags};
use crate::editor::{DiagnosticCells, Gutter, VisualAids};
use crate::window::{Screen, ViewSize};

/// `count` numbered lines.
fn lines(count: usize) -> String {
    (1..=count).map(|line| format!("line {line}\n")).collect()
}

/// An editor whose tiled window's text area is `rows` by `columns`, with line numbers on, on
/// `*scratch*`, and `buffer` added, which no window shows.
fn editor(buffer: Buffer, (rows, columns): (usize, usize)) -> (Editor, BufferId) {
    let mut editor = Editor::default();
    editor.set_visual_aids(VisualAids {
        line_numbers: true,
        ..VisualAids::default()
    });
    editor.set_view_size(ViewSize::new(rows, columns));
    let id = editor.add_buffer(buffer);
    (editor, id)
}

/// What the tiled window draws once it shows `id` scrolled to buffer line `line` (1-based):
/// its regions, its rows and its gutter. It shows the buffer as a visit does, settles its wrap,
/// and puts the view row holding the line at its top, as scrolling does.
fn tiled_at(editor: &mut Editor, id: BufferId, line: usize) -> (WindowRegions, Screen, Gutter) {
    editor.show(id);
    editor.fit_gutter();
    settle(editor);
    let index = editor.selected;
    let buffer = editor.buffer(id).unwrap();
    let display = buffer.display();
    let offset = buffer.text().line_start(line - 1);
    let window = &mut editor.windows[index];
    let row = window.row_of(&display, offset);
    window.set_top(row, &display);
    let window = editor.windows[index].id();
    let regions = *editor.regions(window).unwrap();
    let mut screen = Screen::default();
    editor.screen_of(window, &mut screen);
    let mut gutter = Gutter::default();
    editor.gutter_into(window, &screen, &mut gutter);
    (regions, screen, gutter)
}

/// What `peek` draws: its rows and its gutter.
fn drawn(editor: &Editor, peek: &Peek) -> (Screen, Gutter) {
    let mut screen = Screen::default();
    editor.window_screen_into(peek.window(), &mut screen);
    let mut gutter = Gutter::default();
    editor.window_gutter_into((peek.window(), peek.regions()), &screen, &mut gutter);
    (screen, gutter)
}

/// A peek of `id` the size of the tiled window's text area, at `line`.
fn peek_as_tiled(editor: &Editor, id: BufferId, line: usize) -> Peek {
    let text = editor.tiled_regions().text;
    editor.peek(id, text.columns, text.rows, line).unwrap()
}

/// The gutter's rows' text.
fn numbers(gutter: &Gutter) -> Vec<String> {
    gutter.rows().map(|(text, _)| text.to_owned()).collect()
}

/// Asserts that the peek draws the rows and gutter the tiled window does, no row marked as the
/// cursor's, in regions of the same widths at the frame's origin.
fn same_as_tiled(peek: &Peek, (screen, gutter): (&Screen, &Gutter), tiled: &TiledDrawn) {
    let (regions, tiled_screen, tiled_gutter) = tiled;
    assert_eq!(peek.regions().gutter.columns, regions.gutter.columns);
    assert_eq!(peek.regions().text.columns, regions.text.columns);
    assert_eq!(peek.regions().text.rows, regions.text.rows);
    assert_eq!(
        (peek.regions().text.row, peek.regions().gutter.column),
        (0, 0)
    );
    assert_eq!(screen.rows(), tiled_screen.rows());
    assert_eq!(numbers(gutter), numbers(tiled_gutter));
    assert_eq!(gutter.signs(), tiled_gutter.signs());
    assert!(
        gutter.rows().all(|(_, current)| !current),
        "a peek has no cursor's line"
    );
}

type TiledDrawn = (WindowRegions, Screen, Gutter);

#[test]
fn a_peek_shows_what_a_tiled_window_of_its_size_shows_from_its_line() {
    let (mut editor, id) = editor(Buffer::from_text("a", &lines(200)), (20, 60));
    let before = editor.tiled().0.buffer();
    let peek = peek_as_tiled(&editor, id, 50);
    assert_eq!((peek.buffer(), peek.line()), (id, 50));
    assert_eq!(editor.tiled().0.buffer(), before, "a peek shows nothing");
    let (screen, gutter) = drawn(&editor, &peek);
    assert_eq!(screen.rows().len(), 20);
    let tiled = tiled_at(&mut editor, id, 50);
    same_as_tiled(&peek, (&screen, &gutter), &tiled);
    assert_eq!(numbers(&gutter)[0], " 50 ");
    assert!(
        tiled.2.rows().any(|(_, current)| current),
        "the tiled window marks its cursor's line"
    );
}

#[test]
fn a_peek_wraps_at_its_own_width() {
    let text: String = (1..=40)
        .map(|line| format!("{line} {}\n", "word ".repeat(line % 7 * 6)))
        .collect();
    let (mut editor, id) = editor(Buffer::from_text("w", &text), (15, 40));
    assert!(editor.set_wraps(id, true));
    let peek = peek_as_tiled(&editor, id, 12);
    let (screen, gutter) = drawn(&editor, &peek);
    assert!(screen.rows().iter().any(|row| row.continues), "it wraps");
    assert!(
        screen.rows().iter().all(|row| row.end - row.start <= 40),
        "at its width"
    );
    let tiled = tiled_at(&mut editor, id, 12);
    same_as_tiled(&peek, (&screen, &gutter), &tiled);
}

#[test]
fn a_line_a_fold_hides_puts_the_folds_line_at_the_top() {
    let (mut editor, id) = editor(Buffer::from_text("f", &lines(100)), (20, 60));
    let text = editor.buffer(id).unwrap().text().clone();
    // Lines 10 to 20 hidden after line 9's text.
    let hidden = text.line_end(8)..text.line_end(19);
    assert!(editor.fold(id, hidden, "..."));
    let peek = peek_as_tiled(&editor, id, 15);
    assert_eq!(peek.line(), 15);
    let (screen, gutter) = drawn(&editor, &peek);
    assert_eq!(
        screen.rows()[0].start,
        text.line_start(8),
        "the fold's line"
    );
    assert_eq!(numbers(&gutter)[..2], ["  9 ", " 21 "]);
    let tiled = tiled_at(&mut editor, id, 15);
    same_as_tiled(&peek, (&screen, &gutter), &tiled);
}

#[test]
fn a_line_past_the_end_shows_the_last_and_line_0_the_first() {
    let (editor, id) = editor(Buffer::from_text("a", "one\ntwo\nthree"), (10, 40));
    let peek = editor.peek(id, 40, 10, 10_000).unwrap();
    assert_eq!(peek.line(), 3);
    let (screen, _) = drawn(&editor, &peek);
    let starts: Vec<usize> = screen.rows().iter().map(|row| row.start).collect();
    assert_eq!(starts, [8]);
    let peek = editor.peek(id, 40, 10, 0).unwrap();
    assert_eq!(peek.line(), 1);
    assert_eq!(drawn(&editor, &peek).0.rows().len(), 3);
}

#[test]
fn a_peek_at_the_largest_size_an_agent_asks_for_fills_it() {
    let text: String = (1..=1000)
        .map(|line| format!("{line} {}\n", "word ".repeat(line % 11 * 13)))
        .collect();
    // A tiled window of 300 columns of text beside a gutter of 5.
    let (mut editor, id) = editor(Buffer::from_text("big", &text), (200, 305));
    assert!(editor.set_wraps(id, true));
    let peek = editor.peek(id, 300, 200, 400).unwrap();
    let regions = peek.regions();
    assert_eq!((regions.text.columns, regions.text.rows), (300, 200));
    assert_eq!(
        regions.area().columns,
        305,
        "the gutter is outside its columns"
    );
    let (screen, gutter) = drawn(&editor, &peek);
    assert_eq!(screen.rows().len(), 200);
    let tiled = tiled_at(&mut editor, id, 400);
    same_as_tiled(&peek, (&screen, &gutter), &tiled);
}

#[test]
fn the_gutter_is_beside_the_columns_asked_for_and_zero_is_one() {
    let (editor, id) = editor(Buffer::from_text("a", &lines(10)), (10, 40));
    let peek = editor.peek(id, 3, 2, 1).unwrap();
    let regions = peek.regions();
    assert_eq!((regions.gutter.column, regions.gutter.columns), (0, 4));
    assert_eq!((regions.text.column, regions.text.columns), (4, 3));
    assert_eq!(regions.area().columns, 7);
    let peek = editor.peek(id, 0, 0, 1).unwrap();
    assert_eq!(peek.regions().text.columns, 1);
    assert_eq!(peek.regions().text.rows, 1);
}

#[test]
fn eighty_columns_wrap_at_eighty_with_line_numbers_on() {
    let text = format!(
        "{}
end
",
        "word ".repeat(200)
    );
    let (mut editor, id) = editor(Buffer::from_text("w", &text), (20, 40));
    assert!(editor.set_wraps(id, true));
    let peek = editor.peek(id, 80, 20, 1).unwrap();
    let regions = peek.regions();
    assert!(regions.gutter.columns > 0, "line numbers are on");
    assert_eq!(regions.text.columns, 80);
    assert_eq!(regions.area().columns, regions.gutter.columns + 80);
    let (screen, _) = drawn(&editor, &peek);
    assert_eq!(screen.columns(), 80);
    let wrapped: Vec<usize> = (screen.rows().iter())
        .filter(|row| row.continues)
        .map(|row| row.end_column - row.column)
        .collect();
    assert!(wrapped.len() >= 10, "the long line wraps: {wrapped:?}");
    assert!(
        wrapped.iter().all(|cells| (76..=80).contains(cells)),
        "at 80 columns, not the tiled window's 40: {wrapped:?}"
    );
}

#[test]
fn no_peek_of_a_buffer_that_may_hold_secrets_or_none() {
    let (mut editor, _) = editor(Buffer::from_text("a", ""), (10, 40));
    let secret = editor.add_buffer(secret_buffer());
    assert!(editor.peek(secret, 40, 10, 1).is_none());
    assert!(editor.peek(BufferId(u64::MAX), 40, 10, 1).is_none());
}

/// The cells of `list` as (row, column, columns) from `text`'s origin.
fn from(text: CellRect, list: &[CellRect]) -> Vec<(usize, usize, usize)> {
    list.iter()
        .map(|cell| (cell.row - text.row, cell.column - text.column, cell.columns))
        .collect()
}

/// Each list of `cells` from `text`'s origin.
fn diagnostics(text: CellRect, cells: &DiagnosticCells) -> [Vec<(usize, usize, usize)>; 5] {
    [
        from(text, &cells.error),
        from(text, &cells.warning),
        from(text, &cells.information),
        from(text, &cells.unnecessary),
        from(text, &cells.deprecated),
    ]
}

#[test]
fn a_peek_draws_diagnostics_and_signs_where_a_tiled_window_does() {
    let (mut editor, id) = editor(Buffer::from_text("t.rs", &lines(100)), (20, 60));
    let buffer = editor.buffer_mut(id).unwrap();
    buffer.set_followed(true);
    buffer.set_server(Some(ServerMark::Ready));
    let text = buffer.text().clone();
    let at = |line: usize, columns: Range<usize>| {
        let start = text.line_start(line - 1);
        start + columns.start..start + columns.end
    };
    let plain = Tags {
        unnecessary: false,
        deprecated: false,
    };
    let entries = [
        (at(42, 0..4), Severity::Error, plain),
        (at(45, 5..7), Severity::Warning, plain),
        (
            at(48, 0..2),
            Severity::Information,
            Tags {
                unnecessary: true,
                ..plain
            },
        ),
        (at(3, 0..4), Severity::Error, plain),
    ];
    let new = entries.iter().map(|(range, severity, tags)| New {
        range: range.clone(),
        severity: *severity,
        tags: *tags,
        source: "",
        code: "",
        message: "m",
    });
    let set = Diagnostics::new("server", new, text.len());
    let revision = buffer.revision();
    assert!(buffer.take_diagnostics(revision, set));
    // The tiled window's text area once it shows the buffer, beside a sign column.
    let tiled = tiled_at(&mut editor, id, 40);
    let peek = editor
        .peek(id, tiled.0.text.columns, tiled.0.text.rows, 40)
        .unwrap();
    let (screen, gutter) = drawn(&editor, &peek);
    let mut cells = DiagnosticCells::default();
    let regions = (peek.window(), peek.regions());
    editor.window_diagnostic_cells(regions, &screen, &mut cells);
    let peeked = diagnostics(peek.regions().text, &cells);
    assert_eq!(
        peeked[0],
        [(2, 0, 4)],
        "the error in view, not the one above"
    );
    assert_eq!(gutter.signs().iter().flatten().count(), 3);
    same_as_tiled(&peek, (&screen, &gutter), &tiled);
    let window = editor.tiled().0.id();
    editor.diagnostic_cells(window, &tiled.1, &mut cells);
    assert_eq!(peeked, diagnostics(tiled.0.text, &cells));
}

#[test]
fn a_peek_draws_org_blocks_band_where_a_tiled_window_does() {
    let text = "some text\n#+begin_src rust\nfn main() {}\n#+end_src\nafter\n";
    let mut buffer = Buffer::from_text("notes.org", text);
    assert!(buffer.set_mode(Mode::Org));
    let (mut editor, id) = editor(buffer, (20, 40));
    editor.settle_org_startup();
    editor.org_opened(id);
    let peek = peek_as_tiled(&editor, id, 1);
    let (screen, gutter) = drawn(&editor, &peek);
    let mut band = Vec::new();
    editor.window_block_band_cells((peek.window(), peek.regions()), &screen, &mut band);
    let peeked = from(peek.regions().text, &band);
    assert_eq!(peeked.len(), 3, "the block's three lines");
    let tiled = tiled_at(&mut editor, id, 1);
    same_as_tiled(&peek, (&screen, &gutter), &tiled);
    let window = editor.tiled().0.id();
    editor.block_band_cells(window, &tiled.1, &mut band);
    assert_eq!(peeked, from(tiled.0.text, &band));
}
