//! Tests of the mark of rows below a transcript's view (ADR 0308, as amended): when it shows,
//! where it is, its arrow and its face as the transcript grows, that it is a float, and that a
//! click finds it.
//!
//! Must not depend on: the window or the renderer; a frame's panes are read.

use oso_core::buffer::{Buffer, BufferId, Mode, Replacement};
use oso_core::editor::Editor;
use oso_core::frame::{CellRect, FloatPlace, FrameSize};
use oso_core::window::{DockSlot, WindowId};
use oso_render::{Face, Layer, PaneContent, PaneId};

use super::{BELOW_PANES, COLUMNS, Seen, below_at, marks};
use crate::app::draw::tiled::composer::pill::{PILL_PANES, Pill, pills};
use crate::app::draw::tiled::statuses_into;
use crate::app::draw::{Cells, with_frame};
use crate::app::sessions::NativeSessions;
use crate::sessions::list::SpaceBands;
use crate::sessions::native::sends::Outcome;
use crate::terminal::hosted::Terminals;

/// An editor `rows` by `columns` on a session's transcript of 80 rows, whose composer floats
/// over it: the editor, the transcript's window and its buffer, and its sessions.
fn transcript((rows, columns): (usize, usize)) -> (Editor, WindowId, BufferId, NativeSessions) {
    let mut editor = Editor::default();
    editor.set_frame_size(FrameSize { rows, columns });
    let host = editor.add_native_session_buffer("*claude: s*");
    editor.show(host);
    let window = editor.window().id();
    for row in 0..80 {
        add(&mut editor, host, &format!("row {row}\n"));
    }
    let mut composer = Buffer::from_text("*compose: s*", "");
    composer.set_mode(Mode::Composer);
    let composer = editor.add_buffer(composer);
    editor.set_dock(host, DockSlot::Composer, Some(composer));
    let natives = NativeSessions::sending((host, composer), Outcome::Sends, None);
    (editor, window, host, natives)
}

/// A row added at the transcript's end.
fn add(editor: &mut Editor, host: BufferId, row: &str) {
    let end = editor.buffer(host).unwrap().text().len();
    editor.replace_native_rows(host, end..end, row, &[]);
}

/// Each mark's rows below, its cells and its arrow's face, with `seen` kept.
fn shown(editor: &Editor, seen: &mut Seen) -> Vec<(usize, CellRect, Face)> {
    (marks(editor, &[], seen).into_iter())
        .map(|mark| (mark.rows, mark.cells, mark.face))
        .collect()
}

/// The composer's float over the transcript.
fn float(editor: &Editor, host: BufferId) -> CellRect {
    let composer = editor.dock_window(host, DockSlot::Composer).unwrap();
    editor.frame().floated(composer).unwrap()
}

/// Whether `cells` is in the middle of the `columns` cells from `column`, to the cell.
fn centred(cells: CellRect, (column, columns): (usize, usize)) -> bool {
    let (left, right) = (cells.column - column, column + columns);
    left.abs_diff(right - (cells.column + cells.columns)) <= 1
}

/// Following the end, it shows nothing; scrolled up, it is on the row above the composer's float,
/// in its middle, with the rows below; scrolled back down to the end, it goes.
#[test]
fn a_transcript_scrolled_up_has_the_mark_above_its_composers_middle() {
    // As wide as the window, and with the text's limit far from the window's right edge.
    for (columns, most) in [(100, None), (200, Some(100)), (30, Some(100))] {
        let (mut editor, window, host, _) = transcript((30, columns));
        editor.set_session_text_width(most);
        let mut seen = Seen::new();
        assert!(shown(&editor, &mut seen).is_empty(), "it follows");
        editor.scroll_view(window, -10);
        let area = editor.regions(window).unwrap().text;
        let over = float(&editor, host);
        let [(rows, cells, face)] = shown(&editor, &mut seen)[..] else {
            panic!("one mark");
        };
        assert_eq!(rows, editor.rows_past(window, over.row - area.row));
        assert_eq!(face, Face::Float);
        assert_eq!((cells.row, cells.rows), (over.row - 1, 1));
        assert!(
            centred(cells, (over.column, over.columns)),
            "{cells:?} over {over:?}"
        );
        assert!(editor.scroll_view(window, 100));
        assert!(shown(&editor, &mut seen).is_empty(), "back at the end");
        assert!(seen.is_empty(), "forgotten");
    }
}

/// With a request's line above the float (ADR 0353), it is on the row above the line, and counts the rows
/// under the line among those below.
#[test]
fn it_is_above_a_requests_line() {
    for rows in 1..4 {
        let (mut editor, window, host, _) = transcript((30, 100));
        let line = editor.add_internal_buffer("*request: s*", Mode::Request);
        editor.set_internal_text(line, &vec!["keys"; rows].join("\n"));
        editor.set_dock(host, DockSlot::Request, Some(line));
        assert!(shown(&editor, &mut Seen::new()).is_empty(), "it follows");
        editor.scroll_view(window, -10);
        let area = editor.regions(window).unwrap().text;
        let over = float(&editor, host);
        let (below, cells, _) = shown(&editor, &mut Seen::new())[0];
        assert_eq!(cells.row, over.row - rows - 1);
        assert!(centred(cells, (over.column, over.columns)));
        assert_eq!(below, editor.rows_past(window, over.row - rows - area.row));
    }
}

/// Rows that come while the window is away from the end turn the mark to the done face.
#[test]
fn rows_that_come_while_away_turn_the_mark() {
    let (mut editor, window, host, _) = transcript((30, 100));
    let mut seen = Seen::new();
    editor.scroll_view(window, -10);
    let face = |editor: &Editor, seen: &mut Seen| shown(editor, seen)[0].2;
    assert_eq!(face(&editor, &mut seen), Face::Float);
    add(&mut editor, host, "a new row\n");
    assert_eq!(face(&editor, &mut seen), Face::SessionDone);
}

/// With its composer hidden, it is on the window's last text row, in the middle of the text, not
/// of the window.
#[test]
fn with_the_composer_hidden_it_is_in_the_middle_of_the_last_row() {
    for (most, wide) in [(None, 200), (Some(100), 101)] {
        let (mut editor, window, host, _) = transcript((30, 200));
        editor.set_session_text_width(most);
        editor.set_dock_hidden(host, DockSlot::Composer, true);
        editor.scroll_view(window, -10);
        let area = editor.regions(window).unwrap().text;
        let (_, cells, _) = shown(&editor, &mut Seen::new())[0];
        assert_eq!(cells.row, area.row + area.rows - 1);
        let text = (area.column, area.columns.min(wide));
        assert!(centred(cells, text), "{cells:?} in {area:?}");
    }
}

/// In a window of any width the whole mark is over its text, or there is none; from 12 columns on
/// there is one.
#[test]
fn in_a_narrow_window_it_is_whole_or_not_there() {
    for (hidden, columns) in (1..=40).flat_map(|columns| [(false, columns), (true, columns)]) {
        let (mut editor, window, host, _) = transcript((30, columns));
        editor.set_dock_hidden(host, DockSlot::Composer, hidden);
        editor.scroll_view(window, -10);
        let marks = shown(&editor, &mut Seen::new());
        assert!(columns < 12 || marks.len() == 1, "{columns}, {hidden}");
        for (_, cells, _) in marks {
            let area = editor.regions(window).unwrap().text;
            assert_eq!((cells.rows, cells.columns), (1, COLUMNS));
            assert!(cells.column >= area.column, "{columns}, {hidden}");
            let right = area.column + area.columns;
            assert!(cells.column + cells.columns <= right, "{columns}, {hidden}");
        }
    }
}

/// Its arrow is drawn as an image, but as its character with `[ui] marks = "text"` (ADR 0231);
/// it says nothing else.
#[test]
fn its_arrow_is_an_image_or_its_character() {
    let (mut editor, window, _, natives) = transcript((30, 100));
    editor.scroll_view(window, -10);
    let (terminals, bands) = (Terminals::default(), SpaceBands::default());
    let mut statuses = Vec::new();
    statuses_into(&editor, &mut statuses);
    let drawn = |as_text: bool| {
        let mut cells = Cells::default();
        cells.looks.marks_as_text = as_text;
        let shown_in = (&editor, &terminals, &bands, Some(&natives));
        with_frame(shown_in, None, &statuses, &mut cells, |panes| {
            let id = PaneId(BELOW_PANES + 1);
            let pane = panes.iter().find(|pane| pane.id == id).unwrap();
            let PaneContent::MarkedLines(marked) = &pane.content else {
                panic!("a line with marks");
            };
            let says: String = marked.lines[0].iter().map(|span| span.text).collect();
            (says, marked.marks.to_vec())
        })
    };
    assert_eq!(drawn(false), ("↓ ".to_owned(), vec![(0, 0)]));
    assert_eq!(drawn(true), ("↓ ".to_owned(), vec![]));
}

/// It is a float, and a click on any of its cells finds its window and the rows below, and one
/// beside it nothing.
#[test]
fn the_mark_is_a_float_and_a_click_finds_it() {
    let (mut editor, window, _, natives) = transcript((30, 100));
    editor.scroll_view(window, -10);
    let (terminals, bands) = (Terminals::default(), SpaceBands::default());
    let mut statuses = Vec::new();
    statuses_into(&editor, &mut statuses);
    let shown_in = (&editor, &terminals, &bands, Some(&natives));
    let layers = with_frame(shown_in, None, &statuses, &mut Cells::default(), |panes| {
        [0, 1].map(|part| {
            let id = PaneId(BELOW_PANES + part);
            (panes.iter())
                .find(|pane| pane.id == id)
                .map(|pane| pane.layer)
        })
    });
    assert_eq!(layers, [Some(Layer::FLOAT), Some(Layer::FLOAT_CONTENT)]);
    let mark = &marks(&editor, &[], &mut Seen::new())[0];
    let cells = mark.cells;
    let at = |row, column| below_at(&editor, Some(&natives), row, column);
    let right = cells.column + cells.columns;
    for column in cells.column..right {
        assert_eq!(at(cells.row, column), Some((window, mark.rows)), "{column}");
    }
    for (row, column) in [
        (cells.row, cells.column - 1),
        (cells.row, right),
        (cells.row - 1, cells.column),
        (cells.row + 1, cells.column),
    ] {
        assert_eq!(at(row, column), None, "{row}, {column}");
    }
}

/// The mark and a hidden composer's pill, on one row, never overlap each other; a buffer float,
/// such as a call's questions, that opens over their transcript hides both whole. No two panes
/// in one layer overlap, as the renderer asks.
#[test]
fn the_mark_beside_the_pill_and_under_a_buffer_float_overlaps_no_pane() {
    let (mut editor, window, host, natives) = transcript((30, 100));
    let composer = editor.dock_window(host, DockSlot::Composer).unwrap();
    let draft = editor.window_by_id(composer).unwrap().buffer();
    let typed = Replacement {
        range: 0..0,
        text: "half a thought",
    };
    editor.apply_edits(draft, &[typed]).unwrap();
    editor.set_dock_hidden(host, DockSlot::Composer, true);
    editor.scroll_view(window, -10);
    let shows = |editor: &Editor| {
        let (terminals, bands) = (Terminals::default(), SpaceBands::default());
        let mut statuses = Vec::new();
        statuses_into(editor, &mut statuses);
        let shown_in = (editor, &terminals, &bands, Some(&natives));
        with_frame(shown_in, None, &statuses, &mut Cells::default(), |panes| {
            for (i, a) in panes.iter().enumerate() {
                for b in &panes[..i] {
                    let apart = a.layer != b.layer || !overlap(a.region, b.region);
                    assert!(apart, "{:?} and {:?} overlap in {:?}", a.id, b.id, a.layer);
                }
            }
            let has = |id: u32| panes.iter().any(|pane| pane.id == PaneId(id));
            [BELOW_PANES, BELOW_PANES + 1, PILL_PANES, PILL_PANES + 1].map(has)
        })
    };
    // Also where the two would touch: the mark moves left, two cells from the pill.
    let mut moved = 0;
    for columns in 20..=100 {
        editor.set_frame_size(FrameSize { rows: 30, columns });
        assert!(shows(&editor)[..2] == [true; 2], "{columns}");
        let pills = pills(&editor, Some(&natives));
        let column = |pills: &[Pill]| marks(&editor, pills, &mut Seen::new())[0].cells.column;
        let (centred, beside) = (column(&[]), column(&pills));
        if centred != beside {
            assert_eq!(beside + COLUMNS + 2, pills[0].cells.column, "{columns}");
            assert!(beside < centred);
            moved += 1;
        }
    }
    assert!(moved > 0, "they would touch in some window");
    assert_eq!(shows(&editor), [true; 4], "the mark beside the pill");
    let float = editor.add_internal_buffer("*questions: s*", Mode::Questions);
    editor.set_internal_text(float, &"a question\n".repeat(40));
    let place = FloatPlace::CompletionPlace { rows: 28 };
    editor.open_buffer_float(float, place).unwrap();
    assert_eq!(shows(&editor), [false; 4], "under the questions");
}

/// Whether `a` and `b` share a cell.
fn overlap(a: CellRect, b: CellRect) -> bool {
    a.row < b.row + b.rows
        && b.row < a.row + a.rows
        && a.column < b.column + b.columns
        && b.column < a.column + a.columns
}
