//! Tests of a header's larger name (ADR 0300, as amended): the cells it takes of its row, where it,
//! its pill and the row go, how it is cut, and that there is none without cards.
//!
//! Must not depend on: the window or the renderer; a status's layout and a frame's panes are read.

use oso_core::buffer::Buffer;
use oso_core::editor::{Editor, Status};
use oso_core::frame::{Cards, FrameSize, PixelGrid, PixelRect, Way, WindowLine};
use oso_render::PaneRows;

use super::super::{NAME, header};
use super::*;
use crate::app::draw::tiled::modeline::statuses_into;
use crate::app::draw::{Cells, with_panes};

/// A frame as cards, in cells of 16 by 31 pixels and a scaled font's of 19 by 37.
fn editor(name: &str, width: u32) -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_text(name, "text\n"));
    editor.set_window_line(WindowLine::Header);
    editor.set_pixel_grid(PixelGrid::new(16.0, 31.0).with_scaled(19.0, 37.0));
    editor.set_cards(Some(Cards {
        gap: 12,
        padding: 8,
        sides: 16,
    }));
    editor.set_surface(width, 1000);
    editor.set_frame_size(FrameSize {
        rows: 1,
        columns: 1,
    });
    editor
}

fn regions(editor: &Editor) -> WindowRegions {
    *editor.frame().regions(editor.window().id()).unwrap()
}

/// How a name is measured in cells of 16 by 31 pixels and a scaled font's of 19 by 37.
pub(in super::super) fn larger() -> Larger {
    let editor = editor("main.txt", 1600);
    Larger::of(&editor, &regions(&editor)).unwrap()
}

fn status_of(editor: &Editor) -> Status {
    let mut status = Status::default();
    editor.drawn_status_into(editor.window().id(), &mut status);
    status
}

fn boxed(rows: PaneRows<'_>) -> PixelRect {
    match rows {
        PaneRows::Boxed(rect) => rect,
        rows => panic!("{rows:?}"),
    }
}

#[test]
fn a_name_takes_the_cells_its_larger_letters_cover_and_blanks_hold_them() {
    let editor = editor("main.txt", 1600);
    let (regions, status) = (regions(&editor), status_of(&editor));
    let larger = Larger::of(&editor, &regions).unwrap();
    let laid = header(&status, (None, false, None), (90, Some(larger), None));
    let (_, name) = laid.name.as_ref().unwrap();
    assert_eq!(
        (name.spans[TEXT].text, name.column, name.cells),
        ("main.txt", 1, 8)
    );
    // 8 cells of 19 pixels are 152: ten of 16.
    assert_eq!(laid.spans[AT_NAME].text, " ".repeat(10));
    let row: String = laid.spans.iter().map(|span| span.text).collect();
    assert_eq!(cells_of(&row), 90);
}

#[test]
fn a_name_too_long_is_cut_in_the_larger_font_and_the_row_stays_as_wide() {
    let long = "a_very_long_file_name_that_no_narrow_window_holds.txt";
    let editor = editor(long, 1600);
    let (regions, status) = (regions(&editor), status_of(&editor));
    let larger = Larger::of(&editor, &regions).unwrap();
    let laid = header(&status, (None, false, None), (30, Some(larger), None));
    let (_, name) = laid.name.as_ref().unwrap();
    let text: String = name.spans.iter().map(|span| span.text).collect();
    assert!(text.contains('…') && text.ends_with(".txt"), "{text:?}");
    assert_eq!(cells_of(&text), name.cells);
    let row: String = laid.spans.iter().map(|span| span.text).collect();
    assert_eq!(cells_of(&row), 30, "{row:?}");
    assert!(!row.contains('…'), "{row:?}");
}

#[test]
fn the_pill_is_around_the_name_inside_the_header_s_room() {
    let editor = editor("main.txt", 1600);
    let regions = regions(&editor);
    let larger = Larger::of(&editor, &regions).unwrap();
    let status = status_of(&editor);
    let laid = header(&status, (None, false, None), (90, Some(larger), None));
    let (_, name) = laid.name.as_ref().unwrap();
    let pill = boxed(larger.pill(regions.header, laid.pill, name));
    let name = boxed(larger.name(regions.header, name));
    assert_eq!((name.y, name.height, name.width), (-22.0, 37.0, 152.0));
    assert_eq!((pill.y, pill.height), (-27.0, 47.0));
    assert!(pill.x < name.x && pill.x + pill.width > name.x + name.width);
    let room = editor.frame().header_room(&regions);
    assert_eq!(
        room, 29,
        "three quarters of a line, and what the larger row has over a cell"
    );
    assert!(pill.y >= -(room as f32) && pill.y + pill.height <= 31.0);
}

#[test]
fn a_pill_that_ends_with_the_name_has_as_much_room_after_it_as_before_it() {
    let editor = editor("main.txt", 1600);
    let regions = regions(&editor);
    let larger = Larger::of(&editor, &regions).unwrap();
    let status = status_of(&editor);
    let room = |columns| {
        let laid = header(&status, (None, false, None), (columns, Some(larger), None));
        let (_, name) = laid.name.as_ref().unwrap();
        let pill = boxed(larger.pill(regions.header, laid.pill, name));
        let ends = name.column + larger.row_cells(name.cells) == laid.pill.0 + laid.pill.1;
        let name = boxed(larger.name(regions.header, name));
        let after = pill.x + pill.width - (name.x + name.width);
        (ends, name.x - pill.x, after)
    };
    // 152 pixels of the ten cells' 160: with no mode after the name, the 8 left are not the pill's.
    let (ends, before, after) = room(16);
    assert!(ends);
    assert_eq!(before, after);
    // With its mode after it, the pill is over all its cells.
    let (ends, before, after) = room(90);
    assert!(!ends);
    assert!(after > before + 8.0);
}

#[test]
fn a_modeline_and_a_frame_without_cards_have_no_larger_name() {
    let mut editor = editor("main.txt", 1600);
    editor.set_window_line(WindowLine::Modeline);
    assert_eq!(Larger::of(&editor, &regions(&editor)), None);
    editor.set_window_line(WindowLine::Header);
    assert!(Larger::of(&editor, &regions(&editor)).is_some());
    editor.set_cards(None);
    editor.set_frame_size(FrameSize {
        rows: 20,
        columns: 80,
    });
    assert_eq!(Larger::of(&editor, &regions(&editor)), None);
}

/// The renderer refuses panes that overlap in one layer.
#[test]
fn the_panes_of_a_card_with_a_larger_name_overlap_in_no_layer() {
    let mut editor = editor("main.txt", 1600);
    editor.split_window(Way::Across, false).unwrap();
    let mut statuses = Vec::new();
    statuses_into(&editor, &mut statuses);
    with_panes(&editor, &statuses, &mut Cells::default(), |panes| {
        let names = panes.iter().filter(|pane| pane.layer == NAME).count();
        assert_eq!(names, 2, "one a window");
        let apart = |a: CellRect, b: CellRect| {
            a.row + a.rows <= b.row
                || b.row + b.rows <= a.row
                || a.column + a.columns <= b.column
                || b.column + b.columns <= a.column
        };
        for (at, a) in panes.iter().enumerate() {
            for b in &panes[..at] {
                assert!(a.id != b.id);
                assert!(a.layer != b.layer || apart(a.region, b.region));
            }
        }
    });
}
