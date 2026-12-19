//! A window's status row at its top or its bottom (ADR 0300), and a page's window with none
//! (ADR 0314).
//!
//! Must not depend on: the editor; plain layouts of a few windows.

use crate::frame::docks::DockAsk;
use crate::frame::{
    CellRect, FrameLayout, FrameSize, Hit, Part, Splits, Way, WindowLine, layout, layout_into,
};
use crate::window::WindowId;

const A: WindowId = WindowId::new(0);
const B: WindowId = WindowId::new(1);

fn rect(row: usize, column: usize, rows: usize, columns: usize) -> CellRect {
    CellRect {
        row,
        column,
        rows,
        columns,
    }
}

/// `splits` laid out in a frame of `rows` by 81 columns, its status rows as `line` says.
fn lay(splits: &Splits, rows: usize, line: WindowLine) -> FrameLayout {
    let size = FrameSize { rows, columns: 81 };
    let mut frame = layout(size, splits, A, |_| 0);
    frame.set_line(line);
    layout_into(&mut frame, size, (splits, None, None), A, |_| 0);
    frame
}

/// `A` split `way` into `A` and `B` in a frame of 41 rows (40 tiled) by 81 columns.
fn two(way: Way, line: WindowLine) -> FrameLayout {
    let mut splits = Splits::new(A);
    let frame = lay(&splits, 41, line);
    splits.split(A, way, B, &frame).unwrap();
    lay(&splits, 41, line)
}

#[test]
fn a_header_is_the_window_s_first_row_and_its_text_starts_under_it() {
    let frame = lay(&Splits::new(A), 41, WindowLine::Header);
    let one = frame.regions(A).unwrap();
    assert_eq!(one.header, rect(0, 0, 1, 81));
    assert_eq!(one.text, rect(1, 0, 39, 81));
    assert_eq!(one.gutter.row, 1);
    assert_eq!(one.outer(), rect(0, 0, 40, 81));
    assert_eq!(one.body(), rect(1, 0, 39, 81));
    let modeline = lay(&Splits::new(A), 41, WindowLine::Modeline);
    let below = modeline.regions(A).unwrap();
    assert_eq!(below.header, rect(39, 0, 1, 81));
    assert_eq!(below.text, rect(0, 0, 39, 81));
    assert_eq!(below.body(), rect(0, 0, 39, 81));
    assert_eq!(
        below.outer(),
        one.outer(),
        "the window's cells are the same"
    );
}

#[test]
fn stacked_windows_are_parted_by_the_lower_one_s_header() {
    let frame = two(Way::Down, WindowLine::Header);
    let (a, b) = (frame.regions(A).unwrap(), frame.regions(B).unwrap());
    assert_eq!(a.header.row, 0);
    assert_eq!(b.header.row, a.outer().row + a.outer().rows);
    assert_eq!(b.text.row, b.header.row + 1);
    assert!(
        a.text.rows >= 2 && b.text.rows >= 2,
        "a split leaves two text rows"
    );
    let hit = |row, column| frame.hit(row, column);
    let header = |window| {
        Some(Hit {
            window,
            part: Part::Header,
        })
    };
    assert_eq!(hit(0, 0), header(A));
    assert_eq!(hit(b.header.row, 5), header(B));
    assert_eq!(hit(b.header.row - 1, 5).map(|h| h.part), Some(Part::Text));
    assert_eq!(
        hit(39, 0).map(|h| (h.window, h.part)),
        Some((B, Part::Text))
    );
}

#[test]
fn floats_leave_the_headers_on_the_top_row_in_view() {
    for way in [Way::Down, Way::Across] {
        assert_eq!(two(way, WindowLine::Header).tiled(), rect(1, 0, 39, 81));
        assert_eq!(two(way, WindowLine::Modeline).tiled(), rect(0, 0, 39, 81));
    }
}

#[test]
fn docks_lie_under_the_host_s_text_with_its_header_above_it_all() {
    let mut frame = lay(&Splits::new(A), 32, WindowLine::Header);
    let before = *frame.regions(A).unwrap();
    let ask = DockAsk {
        window: B,
        rows: 5,
        least: 1,
        rank: 0,
        gutter: 0,
        within: usize::MAX,
        in_band: false,
        floats: false,
    };
    assert!(frame.dock(A, &[ask], false));
    let host = *frame.regions(A).unwrap();
    let docked = *frame.regions(B).unwrap();
    assert_eq!(host.header, before.header);
    assert_eq!(host.outer(), before.outer());
    assert_eq!(host.text.rows, before.text.rows - 5);
    assert_eq!(docked.text.row, host.text.row + host.text.rows);
    assert_eq!(docked.header.rows, 0, "a docked window has no status row");
    assert_eq!(host.body(), before.body(), "its body holds its docks");
}

#[test]
fn a_page_s_window_has_no_header_and_its_text_takes_the_row() {
    let mut frame = two(Way::Down, WindowLine::Header);
    let (a, b) = (*frame.regions(A).unwrap(), *frame.regions(B).unwrap());
    frame.drop_headers(&[B]);
    let page = frame.regions(B).unwrap();
    assert_eq!(page.header.rows, 0);
    assert_eq!(page.text.row, b.header.row);
    assert_eq!(page.text.rows, b.text.rows + 1);
    assert_eq!(page.outer(), b.outer());
    assert_eq!(page.body(), page.outer());
    assert_eq!(
        frame.regions(A),
        Some(&a),
        "the other window keeps its header"
    );
    let mut modeline = two(Way::Down, WindowLine::Modeline);
    let before = modeline.clone();
    modeline.drop_headers(&[B]);
    assert_eq!(modeline, before, "a modeline stays under a page");
}

#[test]
fn a_window_too_short_for_a_status_row_has_none_at_either_end() {
    for line in [WindowLine::Header, WindowLine::Modeline] {
        let frame = lay(&Splits::new(A), 2, line);
        let one = frame.regions(A).unwrap();
        assert_eq!(
            (one.header.rows, one.text),
            (0, rect(0, 0, 1, 81)),
            "{line:?}"
        );
    }
}
