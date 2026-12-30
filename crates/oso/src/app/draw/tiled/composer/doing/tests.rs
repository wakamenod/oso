//! Tests of the row above a composer that says what its session does (ADR 0327): where it is, that
//! it gives way to text, what it drops, and that it is no text.
//!
//! Must not depend on: the window or the renderer; a frame's panes are read.

use oso_core::buffer::{Buffer, BufferId, Mode, Replacement};
use oso_core::display_map::Block;
use oso_core::editor::Editor;
use oso_core::frame::{FrameSize, PixelGrid};
use oso_core::window::{DockSlot, Screen, WindowId};
use oso_render::{Face, MarkedLines, PaneContent};

use super::super::below::{Seen, marks};
use super::{Part, TEXT, has_row, pane_id, pill, rows, said, spans};
use crate::app::draw::tiled::statuses_into;
use crate::app::draw::{Cells, with_frame};
use crate::app::sessions::NativeSessions;
use crate::sessions::list::SpaceBands;
use crate::sessions::native::doing::{Doing, End, How};
use crate::sessions::native::sends::Outcome;
use crate::terminal::hosted::Terminals;

/// A transcript of `lines` lines in a window of `columns`, whose composer floats, and its session,
/// which does `doing`.
fn transcript(
    lines: usize,
    columns: usize,
    doing: Doing,
) -> (Editor, WindowId, BufferId, NativeSessions) {
    let mut editor = Editor::default();
    editor.set_frame_size(FrameSize { rows: 30, columns });
    let host = editor.add_native_session_buffer("*claude: s*");
    editor.show(host);
    for line in 0..lines {
        let end = editor.buffer(host).unwrap().text().len();
        editor.replace_native_rows(host, end..end, &format!("line {line}\n"), &[]);
    }
    let mut composer = Buffer::from_text("*compose: s*", "");
    composer.set_mode(Mode::Composer);
    let composer = editor.add_buffer(composer);
    editor.set_dock(host, DockSlot::Composer, Some(composer));
    let natives = NativeSessions::sending((host, composer), Outcome::Sends, None).does(host, doing);
    let window = editor.window().id();
    (editor, window, host, natives)
}

fn running() -> Doing {
    Doing::Running {
        seconds: 92,
        what: Some("Bash".to_owned()),
        steered: false,
    }
}

/// It stands on the row above the float, where a reply's words start, in a transcript longer than
/// its window and in a short one, with the mark, the key and the words each in its face.
#[test]
fn it_is_on_the_blank_row_above_the_composer() {
    for lines in [2, 80] {
        let (editor, window, host, natives) = transcript(lines, 100, running());
        let composer = editor.dock_window(host, DockSlot::Composer).unwrap();
        let float = editor.frame().floated(composer).unwrap();
        let area = editor.regions(window).unwrap().text;
        let [row] = &rows(&editor, Some(&natives), false)[..] else {
            panic!("one row");
        };
        assert_eq!((row.cells.row, row.cells.rows), (float.row - 1, 1));
        assert_eq!(row.cells.column, area.column + 2);
        let mut statuses = Vec::new();
        statuses_into(&editor, &mut statuses);
        let (terminals, bands) = (Terminals::default(), SpaceBands::default());
        let shown = (&editor, &terminals, &bands, Some(&natives));
        with_frame(shown, None, &statuses, &mut Cells::default(), |panes| {
            let pane = (panes.iter())
                .find(|pane| pane.id == pane_id(window, Part::Placeholder))
                .expect("its pane");
            assert_eq!((pane.layer, pane.region), (TEXT, row.cells));
            let PaneContent::MarkedLines(MarkedLines {
                lines: [line],
                marks,
            }) = &pane.content
            else {
                panic!("one line");
            };
            assert_eq!(*marks, [(0, 0)], "its mark is an image");
            let spans: Vec<_> = line.iter().map(|span| (span.text, span.face)).collect();
            assert_eq!(
                spans,
                [
                    ("⠋", Face::SessionWorking),
                    (" ", Face::Prompt),
                    (" 1m 32s", Face::Prompt),
                    (" · Bash", Face::Prompt),
                    (" · ", Face::Prompt),
                    ("C-c C-k", Face::Key),
                    (" stops", Face::Prompt),
                ]
            );
            for other in panes.iter().filter(|other| other.id != pane.id) {
                let apart = other.layer != pane.layer
                    || other.region.row > pane.region.row
                    || other.region.row + other.region.rows <= pane.region.row
                    || other.region.column >= pane.region.column + pane.region.columns
                    || other.region.column + other.region.columns <= pane.region.column;
                assert!(apart, "{:?} overlaps it", other.id);
            }
        });
        let text = editor.buffer(host).unwrap().text().to_string();
        assert!(!text.contains("stops"), "it is no text");
    }
}

/// With `[ui] marks = "text"` the mark is its character, with no more than the words' own blank after
/// it; and words that begin with no mark have no image.
#[test]
fn a_mark_as_text_and_a_turns_end_have_no_image() {
    let end = End {
        how: How::Done,
        millis: Some(42_000),
        cost_usd: None,
    };
    for (doing, as_text, line, image) in [
        (running(), true, "⠋ 1m 32s · Bash · C-c C-k stops", false),
        (running(), false, "⠋  1m 32s · Bash · C-c C-k stops", true),
        (Doing::Compacting(12), false, "⠋  compacting 12s", true),
        (Doing::Ended(end), false, "done 42 s", false),
    ] {
        let (editor, _, _, natives) = transcript(80, 100, doing);
        let rows = rows(&editor, Some(&natives), as_text);
        let spans = spans(&rows);
        let drawn: String = spans[0].iter().map(|span| span.text).collect();
        assert_eq!((drawn.as_str(), rows[0].image), (line, image));
    }
}

/// Scrolled up, text has the row: it says nothing, whatever the session does, and the mark of the
/// rows below is there.
#[test]
fn scrolled_up_it_says_nothing() {
    let end = End {
        how: How::Done,
        millis: Some(42_000),
        cost_usd: None,
    };
    for doing in [running(), Doing::Compacting(12), Doing::Ended(end)] {
        let (mut editor, window, _, natives) = transcript(80, 100, doing);
        assert!(said(&editor, &natives, window).is_some() && has_row(&editor, window));
        editor.scroll_view(window, -10);
        assert!(said(&editor, &natives, window).is_none() && !has_row(&editor, window));
        assert_eq!(marks(&editor, &[], &mut Seen::new()).len(), 1);
    }
}

/// Scrolled up a row at a time, it stays until a line of the transcript comes on its row; then the
/// mark of the rows below is there, and never both.
#[test]
fn text_of_the_transcript_is_never_under_it() {
    let (mut editor, window, _, natives) = transcript(80, 100, running());
    assert!(said(&editor, &natives, window).is_some());
    let mut shown = Vec::new();
    for _ in 0..4 {
        editor.scroll_view(window, -1);
        let marked = !marks(&editor, &[], &mut Seen::new()).is_empty();
        assert_ne!(said(&editor, &natives, window).is_some(), marked);
        shown.push(marked);
    }
    // The transcript's last line ends with a line break: the row after it is empty.
    assert_eq!(shown, [false, true, true, true]);
    editor.scroll_view(window, 4);
    assert!(said(&editor, &natives, window).is_some());
}

/// Nor is it with a picture in view, whose row is as tall as many: the pixels say where text is.
#[test]
fn text_below_a_picture_is_never_under_it() {
    const ROW: u32 = 20;
    let (mut editor, window, host, natives) = transcript(80, 100, running());
    editor.set_pixel_grid(PixelGrid::new(10.0, 20.0));
    // Twelve rows and a half.
    let picture = Block {
        line: 70,
        height: 250,
        key: 1,
    };
    assert!(editor.set_blocks(host, 70..71, &[picture]));
    editor.scroll_view(window, 100);
    assert!(said(&editor, &natives, window).is_some(), "at the end");
    let area = editor.regions(window).unwrap().text;
    let composer = editor.dock_window(host, DockSlot::Composer).unwrap();
    let above = editor.frame().floated(composer).unwrap().row - 1 - area.row;
    let words = i64::from(above as u32 * ROW);
    let mut said_it = [0, 0];
    for step in 0..30 {
        let mut screen = Screen::default();
        editor.drawn_screen_of(window, &mut screen);
        let text = (screen.rows().iter().enumerate()).any(|(at, row)| {
            let (top, height) = screen.span_px(at..at + 1).unwrap();
            let on_it = top < words + i64::from(ROW) && top + i64::from(height) > words;
            on_it && row.line < 80
        });
        let says = said(&editor, &natives, window).is_some();
        assert_eq!(says, !text, "{step} rows up");
        let marked = !marks(&editor, &[], &mut Seen::new()).is_empty();
        assert_ne!(says, marked, "{step} rows up");
        said_it[usize::from(says)] += 1;
        editor.scroll_view(window, -1);
    }
    assert!(said_it[0] > 20 && said_it[1] > 0, "{said_it:?}");
}

/// With its composer hidden it is on the text's last row, over the footer, and under a blank one;
/// scrolled up, text has the row and it says nothing.
#[test]
fn with_its_composer_hidden_it_is_over_the_footer() {
    for lines in [2, 80] {
        let (mut editor, window, host, natives) = transcript(lines, 100, running());
        let above = said(&editor, &natives, window);
        editor.set_dock_hidden(host, DockSlot::Composer, true);
        assert_eq!(said(&editor, &natives, window), above);
        assert!(above.is_some() && has_row(&editor, window));
        let area = editor.regions(window).unwrap().text;
        let [row] = &rows(&editor, Some(&natives), false)[..] else {
            panic!("one row");
        };
        assert_eq!(row.cells.row, area.row + area.rows - 1);
        assert_eq!(row.cells.column, area.column + 2);
        assert_eq!(
            editor.rows_past(window, area.rows - 1),
            0,
            "a row of its own"
        );
        if lines == 80 {
            assert_eq!(
                editor.rows_past(window, area.rows - 2),
                1,
                "no more than one"
            );
            editor.scroll_view(window, -10);
            assert!(said(&editor, &natives, window).is_none() && !has_row(&editor, window));
            assert_eq!(marks(&editor, &[], &mut Seen::new()).len(), 1);
        }
    }
}

/// Beside a hidden draft's pill, on the same row, it ends before that; and while a request's line is
/// there it says nothing.
#[test]
fn over_the_footer_it_gives_way_to_a_pill_and_to_a_requests_line() {
    for columns in [100, 40] {
        let (mut editor, window, host, natives) = transcript(80, columns, running());
        let composer = editor.dock_window(host, DockSlot::Composer).unwrap();
        let draft = editor.window_by_id(composer).unwrap().buffer();
        let typed = Replacement {
            range: 0..0,
            text: "a draft of some words",
        };
        editor.apply_edits(draft, &[typed]).unwrap();
        editor.set_dock_hidden(host, DockSlot::Composer, true);
        let pill = pill::pills(&editor, Some(&natives))
            .pop()
            .expect("its pill");
        let [row] = &rows(&editor, Some(&natives), false)[..] else {
            panic!("one row at {columns}");
        };
        assert_eq!(row.cells.row, pill.cells.row);
        assert!(
            row.cells.column + row.cells.columns < pill.cells.column,
            "{columns}"
        );
        let mut line = Buffer::from_text("*request: s*", "y allows");
        line.set_mode(Mode::Request);
        let line = editor.add_buffer(line);
        editor.set_dock(host, DockSlot::Request, Some(line));
        assert!(!has_row(&editor, window) && said(&editor, &natives, window).is_none());
    }
}

/// A host too short for its composer, which the person did not hide, keeps no row for it.
#[test]
fn a_window_too_short_for_the_composer_has_no_row() {
    let (mut editor, window, host, _) = transcript(80, 100, running());
    editor.set_frame_size(FrameSize {
        rows: 6,
        columns: 100,
    });
    let composer = editor.dock_window(host, DockSlot::Composer).unwrap();
    assert_eq!(editor.frame().floated(composer), None);
    assert!(!has_row(&editor, window));
}

/// In a narrow window its parts drop from the end, and it never passes the composer's edge.
#[test]
fn it_is_no_wider_than_its_composer() {
    let at = |columns| {
        let (editor, window, _, natives) = transcript(80, columns, running());
        said(&editor, &natives, window)
    };
    assert_eq!(at(26).as_deref(), Some("⠋ 1m 32s · Bash"));
    assert_eq!(at(14).as_deref(), Some("⠋ 1m 32s"));
}
