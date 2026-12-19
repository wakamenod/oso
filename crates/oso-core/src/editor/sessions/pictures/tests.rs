//! Tests of point going among a transcript's grids of pictures (ADR 0325), by motions and by a
//! press, and of what the host is asked then.
//!
//! Must not depend on: `command`, `keymap` or the host.

use std::collections::HashMap;

use crate::buffer::{BufferId, PictureGrid, PictureStep, PictureTile};
use crate::display_map::Block;
use crate::editor::{Editor, NativeAction, SessionRequest};
use crate::frame::{FrameSize, PixelGrid};
use crate::selection::{MarkActive, Selection, SelectionSet};

/// The grid's block's key, and the label's line and bounds in [`TEXT`].
const KEY: u64 = 7;
const LINE: usize = 1;
const LABEL: std::ops::Range<usize> = 4..12;
const TEXT: &str = "one\n  label!\ntwo\n";

/// A transcript of [`TEXT`] with a grid of three pictures below its second line: two in a row
/// and one below them, from column 2. A cell is 10 by 20 pixels.
fn editor() -> (Editor, BufferId) {
    let mut editor = Editor::default();
    editor.set_frame_size(FrameSize {
        rows: 12,
        columns: 60,
    });
    editor.set_pixel_grid(PixelGrid::new(10.0, 20.0));
    let id = editor.add_native_session_buffer("*claude: x*");
    editor.replace_native_rows(id, 0..0, TEXT, &[]);
    editor.show(id);
    let block = Block {
        line: LINE,
        height: 110,
        key: KEY,
    };
    assert!(editor.set_blocks(id, 0..4, &[block]));
    let tile = |left, top| PictureTile {
        picture: Some(1),
        left,
        top,
        width: 40,
        height: 50,
    };
    let grid = PictureGrid {
        column: 2,
        tiles: vec![tile(0, 0), tile(50, 0), tile(0, 60)],
        at: 0,
    };
    editor.set_picture_grids(id, HashMap::from([(KEY, grid)]));
    at(&mut editor, LABEL.start);
    (editor, id)
}

fn at(editor: &mut Editor, offset: usize) {
    editor.current_mut().0.selections = SelectionSet::new(offset);
}

fn point(editor: &Editor) -> usize {
    editor.window().selections.primary().cursor
}

fn picture(editor: &Editor, id: BufferId) -> usize {
    editor.buffer(id).unwrap().picture_grid(KEY).unwrap().at
}

/// What the host is asked, each picture point went to.
fn asked(editor: &mut Editor, id: BufferId) -> Vec<usize> {
    (editor.take_session_requests().into_iter())
        .map(|request| match request {
            SessionRequest::Native {
                buffer,
                line: LINE,
                action: NativeAction::Picture(picture),
            } if buffer == id => picture,
            other => panic!("{other:?}"),
        })
        .collect()
}

#[test]
fn point_goes_from_picture_to_picture_and_then_on_from_the_lines_end() {
    let (mut editor, id) = editor();
    let next = |editor: &mut Editor, n| editor.move_among_pictures(PictureStep::Picture, n);
    at(&mut editor, LABEL.start + 3);
    assert_eq!(next(&mut editor, 1), Some(0));
    assert_eq!((picture(&editor, id), point(&editor)), (1, LABEL.start));
    assert_eq!(next(&mut editor, 3), Some(2));
    assert_eq!((picture(&editor, id), point(&editor)), (2, LABEL.end));
    assert_eq!(next(&mut editor, -2), Some(0));
    assert_eq!(next(&mut editor, -1), Some(-1));
    assert_eq!((picture(&editor, id), point(&editor)), (0, LABEL.start));
    // The host hears of each move, and of none where point stayed on its picture.
    assert_eq!(asked(&mut editor, id), [1, 2, 0]);
}

#[test]
fn point_goes_by_rows_and_stays_in_its_column_where_there_is_none() {
    let (mut editor, id) = editor();
    let row = |editor: &mut Editor, n| editor.move_among_pictures(PictureStep::Row, n);
    assert_eq!(row(&mut editor, 1), Some(0));
    assert_eq!(picture(&editor, id), 2);
    at(&mut editor, LABEL.start + 3);
    assert_eq!(row(&mut editor, 1), Some(1));
    assert_eq!((picture(&editor, id), point(&editor)), (2, LABEL.start + 3));
    assert_eq!(asked(&mut editor, id), [2]);
}

#[test]
fn only_one_cursor_of_the_persons_with_no_region_on_the_label_goes_among_them() {
    let (mut editor, id) = editor();
    let next = |editor: &mut Editor| editor.move_among_pictures(PictureStep::Picture, 1);
    for other in [0, LABEL.end + 1, TEXT.len()] {
        at(&mut editor, other);
        assert_eq!(next(&mut editor), None, "{other}");
    }
    at(&mut editor, LABEL.start);
    (editor.current_mut().0.selections).set_mark_active(MarkActive::Active);
    assert_eq!(next(&mut editor), None, "a region");
    let two = vec![Selection::at(0), Selection::at(LABEL.start)];
    editor.current_mut().0.selections = SelectionSet::from_parts(two, 1).unwrap();
    assert_eq!(next(&mut editor), None, "two cursors");
    at(&mut editor, LABEL.start);
    assert_eq!(editor.for_agent(|editor| next(editor)), None, "an agent");
    // Its block gone, as with the pictures off, the line is as any other.
    assert!(editor.set_blocks(id, 0..4, &[]));
    assert_eq!(next(&mut editor), None, "no block");
    assert!(asked(&mut editor, id).is_empty());
}

#[test]
fn a_press_on_a_tile_puts_its_picture_at_point_and_one_beside_it_nothing() {
    let (mut editor, id) = editor();
    let window = editor.window().id();
    at(&mut editor, 0);
    // The block starts below two lines of text, its tiles two cells in.
    let (top, left) = (2 * 20, 2 * 10);
    assert_eq!(
        editor.press_picture(window, top + 10, left + 60),
        Some(LINE)
    );
    assert_eq!((picture(&editor, id), point(&editor)), (1, LABEL.start));
    assert_eq!(editor.press_picture(window, top + 109, left), Some(LINE));
    assert_eq!(picture(&editor, id), 2);
    assert_eq!(asked(&mut editor, id), [1, 2]);
    at(&mut editor, 0);
    for (y, x) in [
        (top + 10, 5),
        (top + 10, left + 45),
        (top + 55, left),
        (30, left),
    ] {
        assert_eq!(editor.press_picture(window, y, x), None, "{y} {x}");
    }
    assert_eq!(point(&editor), 0);
    assert!(asked(&mut editor, id).is_empty());
}

#[test]
fn only_a_transcript_keeps_grids() {
    let mut editor = Editor::default();
    let id = editor.add_internal_buffer("*other*", crate::buffer::Mode::Sessions);
    editor.set_picture_grids(id, HashMap::from([(KEY, PictureGrid::default())]));
    assert!(editor.buffer(id).unwrap().picture_grid(KEY).is_none());
}
