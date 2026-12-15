//! Tests of the mark of rows below a transcript's view (ADR 0308, as amended): when it shows,
//! where it is, what it says as it narrows and as the transcript grows, that it is a float, and
//! that a click finds it.
//!
//! Must not depend on: the window or the renderer; a frame's panes are read.

use oso_core::buffer::{Buffer, BufferId, Mode, Replacement};
use oso_core::editor::Editor;
use oso_core::frame::{CellRect, FloatPlace, FrameSize};
use oso_core::window::{DockSlot, WindowId};
use oso_render::{Face, Layer, PaneId};

use super::{BELOW_PANES, Seen, below_at, marks};
use crate::app::draw::tiled::composer::pill::PILL_PANES;
use crate::app::draw::tiled::statuses_into;
use crate::app::draw::{Cells, with_frame};
use crate::app::sessions::NativeSessions;
use crate::sessions::list::SpaceBands;
use crate::sessions::native::sends::Outcome;
use crate::terminal::hosted::Terminals;

/// An editor `rows` by `columns` on a session's transcript of 80 rows, whose composer floats
/// over it, and sessions that name `M->` the key to its end: the editor, the transcript's
/// window and its buffer, and the sessions.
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

/// Each mark's text, its cells and its first run's face, with `seen` kept.
fn shown(
    editor: &Editor,
    natives: &NativeSessions,
    seen: &mut Seen,
) -> Vec<(String, CellRect, Face)> {
    (marks(editor, Some(natives), &[], seen).into_iter())
        .map(|mark| (mark.text, mark.cells, mark.runs[0].1))
        .collect()
}

/// The top row of the composer's float over the transcript.
fn float_top(editor: &Editor, host: BufferId) -> usize {
    let composer = editor.dock_window(host, DockSlot::Composer).unwrap();
    editor.frame().floated(composer).unwrap().row
}

/// Following the end, it shows nothing; scrolled up, it says the rows below, on the row above
/// the composer's float at the right; scrolled back down to the end, it goes.
#[test]
fn a_transcript_scrolled_up_says_the_rows_below_above_its_composer() {
    let (mut editor, window, host, natives) = transcript((30, 100));
    let mut seen = Seen::new();
    assert!(shown(&editor, &natives, &mut seen).is_empty(), "it follows");
    editor.scroll_view(window, -10);
    let area = editor.regions(window).unwrap().text;
    let [(text, cells, face)] = &shown(&editor, &natives, &mut seen)[..] else {
        panic!("one mark");
    };
    // The 81 rows, the last empty, and the rows above the float, past which 10 more show now.
    let display = editor.buffer(host).unwrap().display();
    let w = editor.window_by_id(window).unwrap();
    let above = float_top(&editor, host) - area.row;
    let below = w.row_count(&display) - w.top_row(&display) - above;
    assert_eq!(text, &format!("↓ {below} rows · M->"));
    assert_eq!(*face, Face::Float);
    assert_eq!(cells.row, float_top(&editor, host) - 1);
    assert_eq!(cells.column + cells.columns, area.column + area.columns - 1);
    assert!(editor.scroll_view(window, 100));
    assert!(
        shown(&editor, &natives, &mut seen).is_empty(),
        "back at the end"
    );
    assert!(seen.is_empty(), "forgotten");
}

/// Rows that come while the window is away from the end turn the mark to the done face.
#[test]
fn rows_that_come_while_away_turn_the_mark() {
    let (mut editor, window, host, natives) = transcript((30, 100));
    let mut seen = Seen::new();
    editor.scroll_view(window, -10);
    let face = |editor: &Editor, seen: &mut Seen| shown(editor, &natives, seen)[0].2;
    assert_eq!(face(&editor, &mut seen), Face::Float);
    add(&mut editor, host, "a new row\n");
    assert_eq!(face(&editor, &mut seen), Face::SessionDone);
}

/// With its composer hidden, it is on the window's last text row.
#[test]
fn with_the_composer_hidden_it_is_on_the_last_row() {
    let (mut editor, window, host, natives) = transcript((30, 100));
    editor.set_dock_hidden(host, DockSlot::Composer, true);
    editor.scroll_view(window, -10);
    let area = editor.regions(window).unwrap().text;
    let marks = shown(&editor, &natives, &mut Seen::new());
    assert_eq!(marks[0].1.row, area.row + area.rows - 1);
}

/// Narrower, the key drops first, then the word, then the count.
#[test]
fn a_narrow_mark_drops_its_key_then_its_word_then_its_count() {
    let said = |columns: usize| {
        let (mut editor, window, _, natives) = transcript((30, columns));
        editor.scroll_view(window, -10);
        (shown(&editor, &natives, &mut Seen::new())
            .into_iter()
            .next())
        .map(|mark| mark.0)
    };
    // 0 with the key, 1 with the word, 2 the count alone, 3 the arrow alone, 4 none: in that
    // order as the window narrows.
    let rank = |text: &Option<String>| match text.as_deref() {
        Some(text) if text.ends_with(" · M->") => 0,
        Some(text) if text.ends_with(" rows") || text.ends_with(" row") => 1,
        Some("↓") => 3,
        Some(text) if text.starts_with("↓ ") => 2,
        _ => 4,
    };
    let ranks: Vec<usize> = (4..=40).rev().map(|columns| rank(&said(columns))).collect();
    assert!(ranks.is_sorted(), "{ranks:?}");
    for kept in 0..=3 {
        assert!(ranks.contains(&kept), "{kept} in {ranks:?}");
    }
}

/// It is a float, and a click on it finds its window and the rows below.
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
    let mark = &marks(&editor, Some(&natives), &[], &mut Seen::new())[0];
    let cells = mark.cells;
    assert_eq!(
        below_at(&editor, Some(&natives), cells.row, cells.column + 1),
        Some((window, mark.rows))
    );
    assert_eq!(
        below_at(&editor, Some(&natives), cells.row, cells.column - 1),
        None
    );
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
