//! What a window shows of a request's block, as it is laid out: which rows can be read, where, and
//! when none can.
//!
//! Must not depend on: the app; the tests lay out an editor's windows.

use std::time::{Duration, Instant};

use oso_core::buffer::{Buffer, BufferId, Mode};
use oso_core::display_map::Block as Picture;
use oso_core::editor::Editor;
use oso_core::frame::{FrameSize, PixelGrid, Way};
use oso_core::window::{DockSlot, Screen, WindowId};
use serde_json::json;

use super::super::{head, put_title, refused, runs};
use super::{View, is_open_over, lie_over, view_of};
use crate::app::draw::over::Over;
use crate::app::sessions::hosting::native::carrier::carrier;
use crate::app::sessions::hosting::native::markdown::tests::native;
use crate::app::sessions::hosting::native::{NativeSessions, put_tail};
use crate::sessions::native::request::reading::{READ_AFTER, Reading};
use crate::sessions::native::request::{Block, Request};
use crate::sessions::native::tail::Part;
use crate::sessions::worker::SessionKey;

#[path = "above_tests.rs"]
mod above;
#[path = "card_tests.rs"]
mod card;
#[path = "over_tests.rs"]
mod over;
#[path = "pill_tests.rs"]
mod pill;

const KEY: SessionKey = 7;

/// A transcript of a few rows in a window of its own, with a request's block and line, and a
/// composer.
struct Setup {
    editor: Editor,
    natives: NativeSessions,
    transcript: BufferId,
    /// What of the block was read.
    reading: Reading,
    now: Instant,
    /// What the last frame drew over the windows' text.
    over: Vec<Over>,
}

impl Setup {
    fn new(size: (usize, usize), command: &str) -> Self {
        let mut editor = Editor::with_buffer(Buffer::from_text("notes.md", "notes\n"));
        editor.set_frame_size(FrameSize {
            rows: size.0,
            columns: size.1,
        });
        let transcript = editor.add_native_session_buffer("*claude: s*");
        editor.set_wraps(transcript, true);
        editor.show(transcript);
        let line = editor.add_internal_buffer("*request: s*", Mode::Request);
        editor.set_internal_text(line, " y  allow");
        editor.set_dock(transcript, DockSlot::Card, Some(line));
        let composer = editor.add_internal_buffer("*compose: s*", Mode::Composer);
        editor.set_dock(transcript, DockSlot::Composer, Some(composer));
        let mut its = native(transcript);
        its.line = Some(line);
        its.composing.buffer = Some(composer);
        let input = json!({"command": command});
        let block = Block::call("Bash", Some(&input), Instant::now());
        editor.refill_wraps();
        put_title(&mut editor, &mut its, &block, ((1, 1), size.1 - 1));
        let body = block.body();
        put_tail(
            &mut editor,
            &mut its,
            Part::Body,
            body.text.clone(),
            runs(body),
        );
        let mut natives = NativeSessions::default();
        natives.map.insert(KEY, its);
        Self {
            editor,
            natives,
            transcript,
            reading: Request::new(block).reading,
            now: Instant::now(),
            over: Vec::new(),
        }
    }

    fn view(&self, watched: bool) -> View {
        let mut view = View::default();
        let mut screen = Screen::default();
        let watched = watched && !is_open_over(&self.editor, false);
        let text = view_of(
            &self.editor,
            &self.natives,
            (KEY, watched),
            (&mut screen, &mut view),
        );
        lie_over(&mut view, text, &self.over);
        view
    }

    /// The frame under way is presented, and half a second goes by with nothing more.
    fn seen(&mut self) {
        let view = self.view(true);
        self.reading.look(&view, true, self.now);
        self.now += READ_AFTER;
        let view = self.view(true);
        self.reading.look(&view, false, self.now);
        self.now += Duration::from_millis(1);
    }

    /// Where each line of the block's body starts, in its bytes.
    fn line_starts(&self) -> Vec<usize> {
        let (text, _) = self.natives.map[&KEY].tail.text(Part::Body);
        let after = text.match_indices('\n').map(|(at, _)| at + 1);
        std::iter::once(0).chain(after).collect()
    }

    fn carrier(&self) -> Option<WindowId> {
        carrier(&self.editor, self.transcript, DockSlot::Card).map(|(id, _)| id)
    }

    fn select(&mut self, slot: DockSlot) {
        let window = self.editor.dock_window(self.transcript, slot).unwrap();
        self.editor.select_window(window);
    }
}

#[test]
fn a_block_in_its_window_is_read_from_its_transcript_and_its_docks() {
    for slot in [None, Some(DockSlot::Card), Some(DockSlot::Composer)] {
        let mut setup = Setup::new((30, 80), "ls\npwd");
        if let Some(slot) = slot {
            setup.select(slot);
        }
        assert_eq!(setup.reading.lines(), (0, 2));
        setup.seen();
        assert!(setup.reading.allows(), "{slot:?}");
    }
}

/// The line says what waits where its block's title is out of view, above the window or under what lies
/// over its bottom (ADR 0353).
#[test]
fn a_title_is_in_view_where_a_row_above_the_line_shows_it() {
    let mut setup = Setup::new((30, 80), &["a line"; 60].join("\n"));
    let window = setup.carrier().unwrap();
    let shows = |setup: &Setup| refused::title_shows(&setup.editor, &setup.natives.map[&KEY]);
    assert!(!shows(&setup), "its end is in view");
    head::show(&mut setup.editor, &setup.natives.map[&KEY], window);
    assert!(shows(&setup), "the title is the top row");
    setup.editor.scroll_view(window, 1);
    assert!(!shows(&setup), "just above the window");
    // Down from the top to the last row above the line, and then under it.
    let its = setup.natives.map.get_mut(&KEY).unwrap();
    let above = "above\n".repeat(60);
    let its_runs = vec![(above.len(), None)];
    put_tail(&mut setup.editor, its, Part::Queue, above, its_runs);
    let native = &setup.natives.map[&KEY];
    head::show_at(&mut setup.editor, window, head::first(native));
    let regions = setup.editor.regions(window).unwrap();
    let rows = super::uncovered(&setup.editor, setup.transcript, regions);
    assert!(
        rows < regions.text.rows,
        "the line and the float cover some"
    );
    for at in 0..rows {
        assert!(shows(&setup), "row {at} of {rows}");
        setup.editor.scroll_view(window, -1);
    }
    assert!(!shows(&setup), "under the line");
}

#[test]
fn white_space_is_marked_where_a_block_is_and_only_there() {
    let mut setup = Setup::new((30, 80), "ls");
    let notes = setup.editor.add_buffer(Buffer::from_text("other", ""));
    assert!(setup.natives.shows_block(setup.transcript));
    assert!(!setup.natives.shows_block(notes));
    let its = setup.natives.map.get_mut(&KEY).unwrap();
    for part in [Part::Title, Part::Body] {
        put_tail(&mut setup.editor, its, part, String::new(), Vec::new());
    }
    assert!(!setup.natives.shows_block(setup.transcript));
}

#[test]
fn nothing_is_read_from_another_window_or_unwatched() {
    let mut setup = Setup::new((30, 80), "ls");
    let view = setup.view(false);
    assert!(!view.attended && view.rows.is_empty());
    let here = setup.carrier().unwrap();
    let beside = setup.editor.split_window(Way::Across, true).unwrap();
    // A second window on the session carries the docks once selected, and is the one that counts.
    assert_eq!(setup.carrier(), Some(beside));
    assert_eq!(setup.view(true).window, Some(beside));
    let notes = setup.editor.add_buffer(Buffer::from_text("other", ""));
    setup.editor.show(notes);
    assert_eq!(setup.carrier(), Some(here));
    assert!(!setup.view(true).attended, "another buffer is selected");
    setup.seen();
    assert_eq!(setup.reading.lines(), (0, 1));
    setup.editor.select_window(here);
    setup.seen();
    assert!(setup.reading.allows());
}

#[test]
fn two_windows_on_the_session_read_only_what_carries_the_docks_shows() {
    let long: String = (0..100).map(|n| format!("echo {n}\n")).collect();
    let mut setup = Setup::new((40, 120), long.trim_end());
    let first = setup.carrier().unwrap();
    let second = setup.editor.split_window(Way::Down, true).unwrap();
    // The other shows the block's start, which is not read there.
    let start = setup.natives.map[&KEY].part_place(Part::Body).start;
    let window = setup.editor.window_by_id(first).unwrap();
    let mut selections = window.selections.clone();
    selections.move_primary(start);
    let top = oso_core::window::Scroll { start, left: 0 };
    (setup.editor).restore_positions_in(first, selections, top);
    assert_eq!(setup.carrier(), Some(second));
    setup.seen();
    assert!(setup.reading.lines().0 > 0, "its end, in the second");
    assert_eq!(setup.reading.unread(), Some(0));
}

#[test]
fn a_block_no_window_shows_wrapped_and_whole_is_not_read() {
    // Too narrow to wrap.
    let mut narrow = Setup::new((30, 14), "ls");
    assert!(!narrow.view(true).wraps);
    narrow.seen();
    assert!(!narrow.reading.may_ask());
    // Lines truncated, and then scrolled sideways.
    let mut cut = Setup::new((30, 40), &"x".repeat(100));
    cut.editor.set_wraps(cut.transcript, false);
    assert!(!cut.view(true).wraps);
    let window = cut.carrier().unwrap();
    cut.editor.scroll_view_sideways(window, 30);
    cut.seen();
    assert!(!cut.reading.may_ask());
    // Wrapped again, it is.
    cut.editor.set_wraps(cut.transcript, true);
    cut.editor.refill_wraps();
    cut.editor.follow_cursor();
    cut.seen();
    assert!(cut.reading.allows());
    // Too short for the docks, so that no line says what a key does.
    let mut short = Setup::new((6, 80), "ls");
    let shown = |setup: &Setup| setup.carrier().is_some();
    assert!(shown(&short));
    short.editor.set_frame_size(FrameSize {
        rows: 4,
        columns: 80,
    });
    assert!(!shown(&short));
    assert!(!short.view(true).attended);
}

#[test]
fn rows_of_a_wrap_not_made_yet_are_not_read() {
    // A window taken narrower, with no budget to wrap its rows again: they are the old width's.
    let words: String = (0..9000).map(|n| format!("{n} ")).collect();
    let mut setup = Setup::new((40, 200), words.trim_end());
    let window = setup.carrier().unwrap();
    // Every command's budget is spent in the windows before it.
    for _ in 0..4 {
        setup.editor.split_window(Way::Across, true).unwrap();
        let mut long = Buffer::from_text("long", &"あ ".repeat(200_000));
        let _ = long.set_mode(Mode::Fundamental);
        let id = setup.editor.add_buffer(long);
        setup.editor.set_wraps(id, true);
        setup.editor.show(id);
        setup
            .editor
            .current_mut()
            .0
            .selections
            .move_primary(300_000);
        setup.editor.follow_cursor();
    }
    setup.editor.select_window(window);
    setup.editor.balance_windows();
    let wide = |setup: &Setup| {
        let view = setup.view(true);
        assert!(view.attended && view.wraps);
        (view.rows.iter())
            .filter(|row| row.cells > view.columns)
            .count()
    };
    assert!(wide(&setup) > 0, "rows of the old width");
    setup.seen();
    assert!(!setup.reading.may_ask(), "{:?}", setup.reading.lines());
    // Wrapped, they are.
    setup.editor.refill_wraps();
    setup.editor.follow_cursor();
    assert_eq!(wide(&setup), 0);
    setup.seen();
    assert!(setup.reading.may_ask());
}

#[test]
fn what_streams_in_above_moves_no_reading_and_a_resize_forgets_none() {
    let long: String = (0..100).map(|n| format!("echo {n}\n")).collect();
    let mut setup = Setup::new((40, 80), long.trim_end());
    setup.seen();
    let (read, of) = setup.reading.lines();
    assert!(read > 0 && read < of);
    // A row above, of a subagent's call.
    let its = setup.natives.map.get_mut(&KEY).unwrap();
    let end = its.placed.end();
    let row = "▸ $ Bash · make\n";
    (setup.editor).replace_native_rows(setup.transcript, end..end, row, &[(row.len(), None)]);
    its.placed.put(0, end..end, row.len());
    setup.seen();
    assert_eq!(setup.reading.lines().0, read, "the same rows at its end");
    // Narrower, and shorter: what was read stays read.
    setup.editor.set_frame_size(FrameSize {
        rows: 20,
        columns: 50,
    });
    setup.seen();
    assert_eq!(setup.reading.lines().0, read);
    // Its start, then.
    let window = setup.carrier().unwrap();
    setup.editor.scroll_view(window, -200);
    for _ in 0..20 {
        setup.seen();
        setup.editor.scroll_view(window, 10);
    }
    setup.seen();
    assert!(setup.reading.allows(), "{:?}", setup.reading.lines());
}

#[test]
fn a_frame_not_presented_whole_reads_nothing() {
    let mut setup = Setup::new((30, 80), "ls");
    for _ in 0..10 {
        let view = setup.view(true);
        setup.reading.look(&view, false, setup.now);
        setup.now += READ_AFTER;
    }
    assert!(!setup.reading.allows() && !setup.reading.may_ask());
    setup.seen();
    assert!(setup.reading.allows());
    // Nothing open over it, but then: the wait starts again, and `y` finds no frame.
    let view = setup.view(false);
    setup.reading.look(&view, true, setup.now);
    assert!(!setup.reading.allows());
}

/// What is under the composer's float, or under its request's line right above that (ADR 0353), is not
/// in view, however many rows the draft and the line have: the rows read are those above the line and
/// no others, and a call with a row under either is not read whole.
#[test]
fn what_is_under_the_composer_or_its_line_is_not_read() {
    let long: String = (0..60).map(|n| format!("echo {n}\n")).collect();
    for (what, columns, draft, keys) in [
        ("an empty draft", 80, 1, 1),
        ("a draft of some rows", 80, 5, 1),
        ("a narrow window, two rows of keys", 44, 1, 2),
        ("a narrow window, three rows of keys", 30, 1, 3),
        ("both", 30, 5, 3),
    ] {
        let mut setup = Setup::new((30, columns), long.trim_end());
        let its = &setup.natives.map[&KEY];
        let (line, composer) = (its.line.unwrap(), its.composing.buffer.unwrap());
        (setup.editor).set_internal_text(line, &vec!["keys"; keys].join("\n"));
        (setup.editor).set_internal_text(composer, &vec!["draft"; draft].join("\n"));
        let window = setup.carrier().unwrap();
        let text = setup.editor.regions(window).unwrap().text;
        let docked = |slot| setup.editor.dock_window(setup.transcript, slot).unwrap();
        let float = (setup.editor.frame().floated(docked(DockSlot::Composer))).unwrap();
        // The line, the draft and the float's edges, over the transcript's last rows.
        assert_eq!(float.rows, draft + 2, "{what}");
        assert_eq!(float.row + float.rows, text.row + text.rows, "{what}");
        let line = setup.editor.regions(docked(DockSlot::Card)).unwrap().text;
        assert_eq!((line.row + line.rows, line.rows), (float.row, keys));
        let above = line.row - text.row;

        let (natives, editor) = (&setup.natives, &mut setup.editor);
        assert!(head::show(editor, &natives.map[&KEY], window), "{what}");
        // The title and the blank row over it have no bytes of the call's.
        let seen = setup.view(true).rows.len();
        assert!(seen > 0 && seen < above, "{what}: {seen} of {above}");
        setup.seen();
        assert_eq!(setup.reading.lines(), (seen, 60), "{what}");

        // At the call's end the last row is in view, over the line: scrolled a row back, it is
        // under the line, and nothing is allowed though every other row was read.
        for _ in 0..60 {
            setup.seen();
            setup.editor.scroll_view(window, 1);
        }
        setup.seen();
        assert!(setup.reading.all_read(), "{what}");
        assert!(setup.reading.allows(), "{what}");
        setup.editor.scroll_view(window, -1);
        while setup
            .view(true)
            .rows
            .last()
            .is_some_and(|row| row.end >= setup.natives.map[&KEY].part_place(Part::Body).len())
        {
            setup.editor.scroll_view(window, -1);
        }
        setup.seen();
        assert!(
            setup.reading.all_read() && !setup.reading.allows(),
            "{what}"
        );
    }
}

/// As a draft grows by a row over a call that fitted, its first rows go out of view, and come back
/// as it is taken out: what was read stays read.
#[test]
fn what_was_read_stays_read_as_the_draft_grows_and_shrinks() {
    let mut setup = Setup::new((24, 80), "ls\npwd");
    setup.seen();
    assert!(setup.reading.allows());
    let composer = setup.natives.map[&KEY].composing.buffer.unwrap();
    for draft in ["a\nb\nc", ""] {
        setup.editor.set_internal_text(composer, draft);
        setup.seen();
        assert_eq!(setup.reading.lines(), (2, 2), "{draft:?}");
    }
    assert!(setup.reading.allows());
}

/// A call whose last row alone is under its request's line, and not under the float, is not read whole:
/// no row the line lies on counts, though the float leaves it free. One a row shorter is.
#[test]
fn a_row_under_the_line_alone_is_not_read() {
    for keys in 1..4 {
        // A call of `rows` rows from its window's top, and how far its last row is under the line's
        // first, once seen.
        let seen = |rows: usize| {
            let mut setup = Setup::new((30, 80), &vec!["ls"; rows].join("\n"));
            let line = setup.natives.map[&KEY].line.unwrap();
            (setup.editor).set_internal_text(line, &vec!["keys"; keys].join("\n"));
            let window = setup.carrier().unwrap();
            setup.editor.scroll_view(window, -200);
            let docked = setup.editor.dock_window(setup.transcript, DockSlot::Card);
            let top = |id| setup.editor.regions(id).unwrap().text.row;
            let first = top(docked.unwrap()) - top(window);
            let mut screen = Screen::default();
            setup.editor.screen_of(window, &mut screen);
            let body = setup.natives.map[&KEY].part_place(Part::Body);
            let last = (screen.rows().iter()).rposition(|row| body.contains(&row.start));
            setup.seen();
            (last.unwrap().checked_sub(first), setup.reading)
        };
        let rows = (1..30).find(|&rows| seen(rows).0 == Some(0)).unwrap();
        let (_, under) = seen(rows);
        assert_eq!(under.lines(), (rows - 1, rows), "{keys}");
        assert!(!under.allows(), "{keys}");
        let (_, above) = seen(rows - 1);
        assert!(above.allows(), "{keys}: all of it above the line");
    }
}

/// With a picture of the turn's above a waiting call, as the person scrolled up to see it, the call's
/// last rows are under the composer's float: they are not read, and nothing is allowed, until they were
/// in view.
#[test]
fn rows_a_picture_above_puts_under_the_composer_are_not_read() {
    let call: String = (0..7).map(|n| format!("echo {n}\n")).collect();
    // Of whole rows of cells, and of some and a part of one.
    for picture in [160, 165] {
        let mut setup = Setup::new((30, 80), call.trim_end());
        setup.editor.set_pixel_grid(PixelGrid::new(8.0, 10.0));
        let its = setup.natives.map.get_mut(&KEY).unwrap();
        let end = its.placed.end();
        let row = "▸ Read · shot.png\n  image · shot.png\n";
        (setup.editor).replace_native_rows(setup.transcript, end..end, row, &[(row.len(), None)]);
        its.placed.put(0, end..end, row.len());
        let text = setup.editor.buffer(setup.transcript).unwrap().text();
        let label = text
            .offset_to_point(text.to_string().find("  image").unwrap())
            .row;
        let block = Picture {
            line: label,
            height: picture,
            key: 1,
        };
        assert!((setup.editor).set_blocks(setup.transcript, label..label + 1, &[block]));
        let window = setup.carrier().unwrap();
        setup.editor.scroll_view(window, -200);

        // The call's rows that are drawn whole above the float.
        let (id, regions) = carrier(&setup.editor, setup.transcript, DockSlot::Card).unwrap();
        let above = super::uncovered(&setup.editor, setup.transcript, regions);
        let mut screen = Screen::default();
        setup.editor.screen_of(id, &mut screen);
        let body = setup.natives.map[&KEY].part_place(Part::Body);
        let drawn = (screen.rows().iter().enumerate())
            .filter(|(_, row)| row.block.is_none() && body.contains(&row.start))
            .filter(|(at, _)| {
                let (top, height) = screen.span_px(*at..at + 1).unwrap();
                top + i64::from(height) <= above as i64 * 10
            })
            .count();
        assert!(drawn > 0 && drawn < 7, "{picture}: {drawn} of 7");

        setup.seen();
        assert!(!setup.reading.allows(), "{picture}: {drawn} of 7 drawn");
        assert_eq!(setup.reading.lines(), (drawn, 7), "{picture}");
        // Row by row to its end, its last row in view.
        let allowed = (0..40).any(|_| {
            setup.editor.scroll_view(window, 1);
            setup.seen();
            setup.reading.allows()
        });
        assert!(allowed, "{picture}: {:?}", setup.reading.lines());
    }
}

/// However a call's text ends, its last row, a blank one too, has to be above its request's line
/// before the call is allowed, and is counted; and unless it is blank, the line comes right under it
/// as the window follows, with no row between (ADR 0353).
#[test]
fn a_calls_last_row_is_read_however_its_text_ends() {
    for (end, blank) in [("", 0), ("\n", 1), ("\n\n\n", 3)] {
        let lines = 40 + blank;
        let command = format!("{}{end}", vec!["ls"; 40].join("\n"));
        let mut setup = Setup::new((30, 80), &command);
        let window = setup.carrier().unwrap();
        let docked = setup.editor.dock_window(setup.transcript, DockSlot::Card);
        let top = |setup: &Setup, id| setup.editor.regions(id).unwrap().text.row;
        let first = top(&setup, docked.unwrap()) - top(&setup, window);
        // The body's rows the window shows above the line, and the rows there after its last.
        let above = |setup: &Setup| {
            let mut screen = Screen::default();
            setup.editor.screen_of(window, &mut screen);
            let body = setup.natives.map[&KEY].part_place(Part::Body);
            let last = (screen.rows().iter().take(first))
                .rposition(|row| body.contains(&row.start))
                .unwrap();
            let ends = screen.rows()[last].end >= body.end;
            (ends, first - 1 - last)
        };
        assert_eq!(above(&setup), (true, usize::from(blank > 0)), "{end:?}");
        // From its top, a row at a time.
        setup.editor.scroll_view(window, -200);
        setup.seen();
        assert!(!setup.reading.allows(), "{end:?}");
        assert_eq!(setup.reading.lines().1, lines, "{end:?}");
        let allowed = (0..60).any(|_| {
            setup.editor.scroll_view(window, 1);
            setup.seen();
            assert_eq!(setup.reading.allows(), above(&setup).0, "{end:?}");
            setup.reading.allows()
        });
        assert!(allowed, "{end:?}");
        assert_eq!(setup.reading.lines(), (lines, lines), "{end:?}");
    }
}

/// A call whose last row is as wide as its window can hold is read as another, and the cursor after it
/// adds no row under it.
#[test]
fn a_last_row_that_fills_its_window_is_read() {
    for wide in 70..90 {
        let mut setup = Setup::new((30, 80), &"x".repeat(wide));
        let end = setup.editor.buffer(setup.transcript).unwrap().text().len();
        setup.editor.current_mut().0.selections.move_primary(end);
        setup.seen();
        assert!(setup.reading.allows(), "{wide}: {:?}", setup.view(true));
        assert_eq!(setup.reading.lines(), (1, 1), "{wide}");
    }
}
