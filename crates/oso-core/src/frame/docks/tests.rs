//! Docked windows' rows inside their host (ADR 0170).
//!
//! Must not depend on: the editor; plain layouts of one window.

use super::{ABOVE_FLOAT, DockAsk, HOST_LEAST};
use crate::frame::{CellRect, FrameLayout, FrameSize, Part, Splits, layout_into, single};
use crate::window::WindowId;

/// One window of `rows` rows of text and a modeline, 80 columns, with a gutter of 4.
fn host(rows: usize) -> FrameLayout {
    single(
        FrameSize {
            rows: rows + 2,
            columns: 80,
        },
        4,
    )
}

const HOST: WindowId = WindowId::new(0);

/// A strip that wants `strip` rows, a card `card`, and a composer `composer`, as the editor
/// asks: the composer's least is one, and its rows go first.
fn asks(strip: usize, card: usize, composer: usize) -> [DockAsk; 3] {
    [
        DockAsk {
            window: WindowId::new(1),
            rows: strip,
            least: 0,
            rank: 2,
            gutter: 0,
            within: usize::MAX,
            from: 0,
            floats: false,
            above_float: false,
        },
        DockAsk {
            window: WindowId::new(2),
            rows: card,
            least: 0,
            rank: 1,
            gutter: 0,
            within: usize::MAX,
            from: 0,
            floats: false,
            above_float: false,
        },
        DockAsk {
            window: WindowId::new(3),
            rows: composer,
            least: 1,
            rank: 0,
            gutter: 2,
            within: usize::MAX,
            from: 0,
            floats: false,
            above_float: false,
        },
    ]
}

fn rows(frame: &FrameLayout, id: u64) -> usize {
    frame
        .regions(WindowId::new(id))
        .map_or(0, |regions| regions.text.rows)
}

#[test]
fn docks_take_rows_from_the_hosts_bottom_above_its_modeline() {
    let mut frame = host(30);
    let modeline = frame.regions(HOST).unwrap().header;
    assert!(frame.dock(HOST, &asks(1, 5, 3), (false, false)));
    let host = *frame.regions(HOST).unwrap();
    assert_eq!(host.text.rows, 30 - 9);
    assert_eq!(
        host.header, modeline,
        "the modeline stays the host's last row"
    );
    let ids: Vec<u64> = frame.windows().iter().map(|(id, _)| id.get()).collect();
    assert_eq!(ids, [0, 1, 2, 3], "each after its host, top to bottom");
    let composer = *frame.regions(WindowId::new(3)).unwrap();
    assert_eq!(composer.text.row + composer.text.rows, modeline.row);
    assert_eq!(composer.gutter.columns, 2);
    assert_eq!(composer.text.column, host.gutter.column + 2);
    assert_eq!(
        composer.text.columns + 2,
        host.gutter.columns + host.text.columns
    );
    assert_eq!(composer.header.rows, 0);
    assert!(frame.docks_hidden().is_empty());
}

#[test]
fn a_short_host_keeps_its_least_and_the_composer_its_rows_first() {
    // 2 rows for the host, then 8: the composer's 3, the request's 5, and none for the strip.
    let mut frame = host(10);
    assert!(frame.dock(HOST, &asks(1, 6, 3), (false, false)));
    assert_eq!(frame.regions(HOST).unwrap().text.rows, HOST_LEAST);
    assert_eq!(
        (rows(&frame, 1), rows(&frame, 2), rows(&frame, 3)),
        (0, 5, 3)
    );
    assert!(!frame.regions(WindowId::new(1)).unwrap().has_cells());
}

#[test]
fn a_host_too_short_hides_its_docks_and_says_so() {
    let mut frame = host(HOST_LEAST);
    assert!(!frame.dock(HOST, &asks(0, 0, 1), (false, false)));
    assert_eq!(frame.docks_hidden(), [HOST]);
    assert_eq!(frame.regions(HOST).unwrap().text.rows, HOST_LEAST);
    assert!(frame.regions(WindowId::new(3)).is_none());
}

/// The asks of [`asks`] with the composer floating (ADR 0308).
fn floating(strip: usize, card: usize, composer: usize) -> [DockAsk; 3] {
    let mut asks = asks(strip, card, composer);
    asks[2].floats = true;
    asks
}

#[test]
fn a_floating_dock_lies_over_the_hosts_text_above_the_carved_ones_with_the_footer_inside() {
    let mut frame = host(30);
    let before = *frame.regions(HOST).unwrap();
    let modeline = before.header;
    assert!(frame.dock(HOST, &floating(1, 2, 3), (true, false)));
    let host = *frame.regions(HOST).unwrap();
    assert_eq!(
        host.text.rows,
        30 - 3,
        "a strip and a card: none for the float, or the footer in it"
    );
    let strip = frame.regions(WindowId::new(1)).unwrap().text;
    let card = frame.regions(WindowId::new(2)).unwrap().text;
    let footer = frame.footer(HOST).unwrap();
    let tops = [strip, card, modeline].map(|rect| rect.row);
    let first = host.text.row + host.text.rows;
    assert_eq!(tops, [0, 1, 3].map(|row| first + row));
    // Over the host's last rows: its text and an edge row above and below, a cell in from the
    // host's gutter and text on each side, and its text a cell in from its edge.
    let float = frame.floated(WindowId::new(3)).unwrap();
    assert_eq!(
        float.row + float.rows,
        first,
        "its bottom edge on the strip's top"
    );
    assert_eq!((float.rows, float.column, float.columns), (6, 1, 78));
    let composer = *frame.regions(WindowId::new(3)).unwrap();
    assert_eq!((composer.text.row, composer.text.rows), (float.row + 1, 3));
    // The footer is under its text, as wide as its gutter and text.
    let under = CellRect {
        row: float.row + 4,
        column: 2,
        rows: 1,
        columns: 76,
    };
    assert_eq!(footer, under);
    assert_eq!((composer.gutter.column, composer.gutter.columns), (2, 2));
    assert_eq!((composer.text.column, composer.text.columns), (4, 74));
    assert_eq!(composer.origin(), host.origin(), "its host's grid");
    assert_eq!(
        frame.floated(WindowId::new(1)),
        None,
        "a carved dock does not float"
    );
    let ids: Vec<u64> = frame.windows().iter().map(|(id, _)| id.get()).collect();
    assert_eq!(ids, [0, 1, 2, 3], "the order of the docks is as it was");
    // The float's cells are its own, for the pointer, though the host's text is under them.
    let hit = |row, column| {
        frame
            .hit(row, column)
            .map(|hit| (hit.window.get(), hit.part))
    };
    assert_eq!(hit(float.row, 40), Some((3, Part::Padding)));
    assert_eq!(
        hit(float.row + float.rows - 1, 40),
        Some((3, Part::Padding))
    );
    assert_eq!(hit(composer.text.row, 1), Some((3, Part::Padding)));
    assert_eq!(hit(composer.text.row, 2), Some((3, Part::Gutter)));
    assert_eq!(hit(composer.text.row, 40), Some((3, Part::Text)));
    assert_eq!(
        hit(composer.text.row, 0),
        Some((0, Part::Gutter)),
        "the host's beside it"
    );
    assert_eq!(hit(float.row - 1, 40), Some((0, Part::Text)));
    assert_eq!(
        hit(footer.row, 40),
        Some((3, Part::Padding)),
        "the float's, not its host's"
    );
    assert!(frame.docks_hidden().is_empty());
    // Laid out again, with no docks, none is left over.
    let (size, splits) = (frame.size(), Splits::new(HOST));
    layout_into(&mut frame, size, (&splits, None, None), HOST, |_| 4);
    assert_eq!(
        (frame.footer(HOST), frame.floated(WindowId::new(3))),
        (None, None)
    );
}

/// From the tallest host down: the float keeps the host's rows above it and gives up its own
/// rows first, then hides alone and says so; the footer goes before the carved docks' rows.
#[test]
fn a_short_host_shrinks_the_float_then_hides_it_and_keeps_the_carved_docks() {
    let mut seen = Vec::new();
    for rows in (0..20).rev() {
        let mut frame = host(rows);
        let docked = frame.dock(HOST, &floating(1, 3, 2), (true, false));
        let text = |id: u64| frame.regions(WindowId::new(id)).map_or(0, |r| r.text.rows);
        let float = frame.floated(WindowId::new(3));
        let has = (
            docked,
            frame.footer(HOST).is_some(),
            text(1),
            text(2),
            text(3),
            frame.docks_hidden() == [HOST],
        );
        if let Some(float) = float {
            let host = frame.regions(HOST).unwrap().text;
            assert!(float.row >= host.row + ABOVE_FLOAT, "{rows}");
            assert_eq!(float.row + float.rows, host.row + host.rows, "{rows}");
            let footer = usize::from(has.1);
            assert_eq!(float.rows, text(3) + 2 + footer, "{rows}: the footer in it");
        }
        if docked {
            let carved = has.1 && float.is_none();
            let total = text(0) + text(1) + text(2) + usize::from(carved);
            assert_eq!(
                total, rows,
                "every row is one's, the float's and its footer's none"
            );
            assert!(text(0) >= HOST_LEAST);
        }
        seen.push(has);
    }
    seen.dedup();
    assert_eq!(
        seen,
        [
            (true, true, 1, 3, 2, false),
            (true, false, 1, 3, 2, false),
            (true, false, 0, 3, 2, false),
            (true, false, 0, 2, 2, false),
            (true, false, 0, 1, 2, false),
            (true, false, 0, 0, 2, false),
            (true, false, 0, 0, 1, false),
            (true, false, 1, 3, 0, true),
            (true, false, 0, 3, 0, true),
            (true, false, 0, 2, 0, true),
            (true, false, 0, 1, 0, true),
            (false, false, 0, 0, 0, true),
        ]
    );
}

#[test]
fn a_float_too_narrow_for_its_gutter_and_a_cell_of_text_hides() {
    let mut frame = single(
        FrameSize {
            rows: 32,
            columns: 6,
        },
        0,
    );
    assert!(!frame.dock(HOST, &floating(0, 0, 1)[2..], (false, false)));
    assert_eq!(frame.floated(WindowId::new(3)), None);
    assert_eq!(frame.docks_hidden(), [HOST]);
}

#[test]
fn a_footer_is_under_carved_docks_and_under_none() {
    let mut frame = host(10);
    // A request's line, with the composer away.
    assert!(frame.dock(HOST, &asks(0, 2, 1)[1..2], (true, false)));
    let line = frame.regions(WindowId::new(2)).unwrap().text;
    assert_eq!(frame.footer(HOST).unwrap().row, line.row + line.rows);
    // The composer hidden, and nothing else docked: the footer stays.
    let mut bare = host(10);
    assert!(!bare.dock(HOST, &[], (true, false)));
    assert_eq!(bare.footer(HOST).map(|row| row.row), Some(9));
    assert_eq!(bare.regions(HOST).unwrap().text.rows, 9);
}

/// A request's line of `line` rows and a composer of `composer`, which floats, after a strip of one.
fn asks_with_line(line: usize, composer: usize) -> [DockAsk; 3] {
    let mut asks = asks(1, line, composer);
    asks[1].least = line;
    asks[1].above_float = true;
    asks[2].floats = true;
    asks
}

/// What goes with a draft has its row in the float between its text and the footer (ADR 0373), none
/// of the host's; a host with one row to spare keeps the footer, and one whose composer does not
/// float has no such row.
#[test]
fn what_goes_with_a_draft_has_a_row_above_the_footer_where_there_is_room() {
    let mut frame = host(30);
    assert!(frame.dock(HOST, &floating(1, 2, 3), (true, true)));
    let text = frame.regions(WindowId::new(3)).unwrap().text;
    let float = frame.floated(WindowId::new(3)).unwrap();
    let (attached, footer) = (frame.attached(HOST).unwrap(), frame.footer(HOST).unwrap());
    assert_eq!(text.rows, 3);
    assert_eq!(attached.row, text.row + text.rows);
    assert_eq!(footer.row, attached.row + 1);
    assert_eq!(
        (attached.column, attached.columns),
        (footer.column, footer.columns)
    );
    assert_eq!(float.rows, 3 + 2 + 2);
    assert_eq!(frame.regions(HOST).unwrap().text.rows, 30 - 3);
    let mut seen = Vec::new();
    for rows in (0..20).rev() {
        let mut frame = host(rows);
        frame.dock(HOST, &floating(0, 0, 2)[2..], (true, true));
        seen.push((frame.attached(HOST).is_some(), frame.footer(HOST).is_some()));
    }
    seen.dedup();
    assert_eq!(seen[..3], [(true, true), (false, true), (false, false)]);
    let mut carved = host(30);
    assert!(carved.dock(HOST, &asks(1, 2, 3), (true, true)));
    assert_eq!(carved.attached(HOST), None);
}

/// A request's line lies over its host's text right above the composer's float, with every row it has
/// and as wide as that text; the float keeps its rows, the footer's among them, and its place. The
/// cells there are the line's, and it is between its host and the composer.
#[test]
fn a_requests_line_lies_right_above_the_float_which_stays_as_it_was() {
    use crate::frame::Side;
    let mut alone = host(30);
    assert!(alone.dock(
        HOST,
        &[asks_with_line(1, 2)[0], asks_with_line(1, 2)[2]],
        (true, false)
    ));
    for line in 1..4 {
        let mut frame = host(30);
        let before = rows(&frame, 0);
        assert!(frame.dock(HOST, &asks_with_line(line, 2), (true, false)));
        assert_eq!(rows(&frame, 0), before - 1, "the strip's alone");
        let float = frame.floated(WindowId::new(3)).unwrap();
        assert_eq!(Some(float), alone.floated(WindowId::new(3)));
        assert_eq!(frame.footer(HOST), alone.footer(HOST));
        assert!(frame.footer(HOST).is_some());
        let host = *frame.regions(HOST).unwrap();
        let its = frame.regions(WindowId::new(2)).unwrap();
        assert_eq!((its.text.row, its.text.rows), (float.row - line, line));
        let area = host.area();
        assert_eq!(
            (its.text.column, its.text.columns),
            (area.column, area.columns)
        );
        assert_eq!(its.origin(), host.origin(), "its host's grid");
        assert_eq!(frame.floated(WindowId::new(2)), Some(its.text));
        let hit = |row| frame.hit(row, 40).map(|hit| (hit.window.get(), hit.part));
        assert_eq!(hit(float.row - line - 1), Some((0, Part::Text)));
        assert_eq!(hit(float.row - line), Some((2, Part::Text)));
        assert_eq!(hit(float.row - 1), Some((2, Part::Text)));
        assert_eq!(hit(float.row), Some((3, Part::Padding)));
        let next = |id, side| frame.docked_neighbour(WindowId::new(id), side, 40);
        let window = |id| Some(Some(WindowId::new(id)));
        assert_eq!(next(2, Side::Down), window(3));
        assert_eq!(next(3, Side::Up), window(2));
    }
}

/// A line is over the columns of its host's text alone: past the margin that centres it, and up to
/// where it wraps.
#[test]
fn a_requests_line_is_as_wide_as_the_text_it_is_over() {
    let mut frame = host(30);
    let mut asks = asks_with_line(1, 1);
    for ask in &mut asks {
        (ask.from, ask.within) = (10, 60);
    }
    assert!(frame.dock(HOST, &asks, (true, false)));
    let its = frame.regions(WindowId::new(2)).unwrap().text;
    let left = frame.regions(HOST).unwrap().area().column;
    assert_eq!((its.column, its.columns), (left + 10, 50));
    let float = frame.floated(WindowId::new(3)).unwrap();
    assert_eq!((float.column, float.columns), (left + 11, 48));
}

/// With no room for the float and the whole line above it, the line is carved from the host as before,
/// whole too, and the float alone hides.
#[test]
fn a_line_that_does_not_fit_with_the_float_is_carved_whole() {
    for height in 3..24 {
        for line in 1..4 {
            let mut frame = host(height);
            let before = rows(&frame, 0);
            let shown = frame.dock(HOST, &asks_with_line(line, 1), (true, false));
            let its = rows(&frame, 2);
            assert_eq!(
                its,
                if shown { line } else { 0 },
                "{height}: all of it or none"
            );
            match frame.floated(WindowId::new(3)) {
                Some(float) => {
                    let footer = usize::from(frame.footer(HOST).is_some());
                    assert_eq!(float.rows, 1 + footer + 2);
                    let above = rows(&frame, 0) - float.rows - line;
                    assert!(above >= ABOVE_FLOAT, "{height}: {above}");
                }
                None if shown => assert!(rows(&frame, 0) + line <= before),
                None => {}
            }
        }
    }
}
