//! The blank room above a request in a conversation shorter than its window (ADR 0353): where it
//! puts the request, and that nothing is read by it.
//!
//! Must not depend on: the app; the tests lay out an editor's windows.

use std::time::Duration;

use oso_core::display_map::Block as Picture;
use oso_core::frame::{FrameSize, PixelGrid, Way};
use oso_core::window::{DockSlot, Screen, WindowId};

use super::super::super::above::{KEY as ROOM, fit};
use super::super::super::{put_title, refused};
use super::{KEY, Part, READ_AFTER, Setup, put_tail};
use crate::sessions::native::request::Block;
use crate::sessions::native::request::questions::tests::asked;

/// A cell's height in pixels.
const CELL: u32 = 10;

fn setup(size: (usize, usize), command: &str) -> Setup {
    let mut setup = Setup::new(size, command);
    (setup.editor).set_pixel_grid(PixelGrid::new(8.0, 10.0));
    setup
}

impl Setup {
    fn fit(&mut self) -> bool {
        fit(&mut self.editor, &self.natives.map[&KEY])
    }

    /// The height of the room, and that it is the only block but `others`.
    fn room(&self) -> u32 {
        let native = &self.natives.map[&KEY];
        let display = self.editor.buffer(self.transcript).unwrap().display();
        let at = display.offset_to_display_point(native.part_place(Part::Title).start);
        display.block_height_below(at.row)
    }

    /// Where the bottom of the transcript's last row is in `window`, in pixels from its top, and
    /// whether its first row is at the window's top.
    fn last_row(&self, window: WindowId) -> (i64, bool) {
        let mut screen = Screen::default();
        self.editor.screen_of(window, &mut screen);
        let len = self.editor.buffer(self.transcript).unwrap().text().len();
        let rows = screen.rows();
        let last = rows.iter().rposition(|row| row.block.is_none()).unwrap();
        assert_eq!(rows[last].end, len, "its last row is in view");
        let (top, height) = screen.span_px(last..last + 1).unwrap();
        let first = rows[0].start == 0 && screen.vscroll() == 0;
        (top + i64::from(height), first)
    }

    /// The pixels of the rows the person sees of `window`.
    fn seen_px(&self, window: WindowId) -> i64 {
        let regions = self.editor.regions(window).unwrap();
        let rows = super::super::uncovered(&self.editor, self.transcript, regions);
        i64::try_from(rows).unwrap() * i64::from(CELL)
    }

    /// Rows of the session's above the request, `lines` of them.
    fn put_above(&mut self, lines: usize) {
        let its = self.natives.map.get_mut(&KEY).unwrap();
        let text = "above\n".repeat(lines);
        let runs = vec![(text.len(), None)];
        put_tail(&mut self.editor, its, Part::Queue, text, runs);
    }

    /// The request is right above its keys' row, and the transcript's first row at the top.
    fn assert_at_keys(&self, what: &str) {
        let window = self.carrier().unwrap();
        let wanted = (self.seen_px(window), true);
        assert_eq!(self.last_row(window), wanted, "{what}");
    }

    fn size(&mut self, rows: usize) {
        self.editor.set_frame_size(FrameSize { rows, columns: 80 });
    }

    fn draft(&mut self, text: &str) {
        let composer = self.natives.map[&KEY].composing.buffer.unwrap();
        self.editor.set_internal_text(composer, text);
        let size = self.editor.frame().size();
        self.editor.set_frame_size(size);
    }
}

#[test]
fn a_short_conversations_request_is_right_above_its_keys_row() {
    let mut setup = setup((30, 80), "ls\npwd");
    setup.put_above(3);
    assert!(
        setup.last_row(setup.carrier().unwrap()).0 < 100,
        "at the top"
    );
    assert!(setup.fit());
    setup.assert_at_keys("as it comes");
    assert!(!setup.fit(), "nothing changed");
    // Rows that come above take of the room, and leave the request where it was.
    setup.put_above(6);
    assert!(setup.fit());
    setup.assert_at_keys("rows above");
    // The window lower, then taller, and the draft of more lines, then of none.
    for rows in [24, 40, 30] {
        setup.size(rows);
        assert!(setup.fit());
        setup.assert_at_keys(&format!("{rows} rows"));
    }
    for draft in ["a\nb\nc", ""] {
        setup.draft(draft);
        assert!(setup.fit(), "{draft:?}");
        setup.assert_at_keys(&format!("{draft:?}"));
    }
}

#[test]
fn a_conversation_that_does_not_fit_has_no_room_and_follows_its_end() {
    let mut setup = setup((30, 80), "ls");
    assert!(setup.fit());
    assert!(setup.room() > 0);
    setup.put_above(60);
    assert!(setup.fit());
    assert_eq!(setup.room(), 0);
    let window = setup.carrier().unwrap();
    assert_eq!(setup.last_row(window), (setup.seen_px(window), false));
    // Shorter again, it has one again.
    setup.put_above(2);
    assert!(setup.fit());
    setup.assert_at_keys("short again");
    // One request taller than its window.
    let mut tall = self::setup((30, 80), &["ls"; 60].join("\n"));
    assert!(!tall.fit());
    assert_eq!(tall.room(), 0);
}

#[test]
fn the_view_of_a_person_who_reads_above_does_not_move() {
    let mut setup = setup((30, 80), "ls");
    setup.put_above(60);
    let window = setup.carrier().unwrap();
    setup.editor.scroll_view(window, -20);
    let before = setup.editor.window_by_id(window).unwrap().scroll();
    assert!(!setup.fit());
    let after = setup.editor.window_by_id(window).unwrap().scroll();
    assert_eq!(before, after);
}

#[test]
fn a_picture_of_any_height_above_leaves_the_request_at_its_keys_row() {
    for height in [40, 43, 7] {
        let mut setup = setup((30, 80), "ls\npwd");
        setup.put_above(3);
        // Right above the blank line that is the request's own.
        let picture = Picture {
            line: 2,
            height,
            key: 1,
        };
        assert!((setup.editor).set_blocks(setup.transcript, 2..3, &[picture]));
        assert!(setup.fit());
        setup.assert_at_keys(&format!("{height}"));
        let display = setup.editor.buffer(setup.transcript).unwrap().display();
        assert_eq!(display.block_height_below(2), height, "the picture stays");
        // It is set again, taller, as its row is drawn again: the room is not its to take away.
        let taller = Picture {
            height: height + 11,
            ..picture
        };
        let room = setup.room();
        assert!((setup.editor).set_blocks(setup.transcript, 0..3, &[taller]));
        assert_eq!(setup.room(), room);
        assert!(setup.fit());
        setup.assert_at_keys(&format!("{height} and 11"));
        setup.seen();
        assert!(setup.reading.allows(), "{height}");
    }
}

/// A reply's title is taller than a cell (ADR 0354, step 9): the room is what its own pixels leave.
#[test]
fn a_larger_heading_above_leaves_the_request_at_its_keys_row() {
    for titles in [&[0][..], &[0, 2, 4]] {
        let mut setup = setup((30, 80), "ls\npwd");
        (setup.editor).set_pixel_grid(PixelGrid::new(8.0, 10.0).with_scaled(10.0, 13.0));
        setup.put_above(6);
        assert!(setup.fit());
        let room = setup.room();
        assert!((setup.editor).set_native_titles(setup.transcript, 0..6, titles));
        assert!(setup.fit());
        let taller = u32::try_from(titles.len() * 3).unwrap();
        assert_eq!(setup.room(), room - taller);
        setup.assert_at_keys(&format!("{titles:?}"));
        assert!(!setup.fit());
        setup.seen();
        assert!(setup.reading.allows(), "{titles:?}");
    }
}

/// The count goes from `1 of 2` to `1 of 1` while the person reads or presses `y`: what looks next
/// finds each row where it was, so the wait goes on, and the frame shows no other place.
#[test]
fn a_title_replaced_moves_no_row_of_the_request() {
    let mut setup = setup((30, 80), "ls\npwd");
    setup.put_above(3);
    let title = |setup: &mut Setup, of| {
        let input = serde_json::json!({"command": "ls\npwd"});
        let block = Block::call("Bash", Some(&input), setup.now);
        let its = setup.natives.map.get_mut(&KEY).unwrap();
        put_title(&mut setup.editor, its, &block, ((1, of), 79));
    };
    title(&mut setup, 2);
    setup.fit();
    let before = setup.view(true);
    assert_eq!(before.rows.len(), 2);
    setup.reading.look(&before, true, setup.now);
    setup.now += READ_AFTER / 2;
    title(&mut setup, 1);
    // Also before the room is fitted again, which has nothing to change.
    assert_eq!(setup.view(true), before);
    assert!(!setup.fit());
    let after = setup.view(true);
    assert_eq!(after, before);
    assert!(!setup.reading.look(&after, false, setup.now));
    setup.now += READ_AFTER / 2;
    let view = setup.view(true);
    setup.reading.look(&view, false, setup.now);
    assert!(setup.reading.allows());
}

/// Rows that move are looked at anew: half a second from the frame that shows them there.
#[test]
fn a_request_that_moves_waits_anew() {
    let mut setup = setup((30, 80), "ls\npwd");
    setup.fit();
    let view = setup.view(true);
    setup.reading.look(&view, true, setup.now);
    setup.now += READ_AFTER.checked_sub(Duration::from_millis(1)).unwrap();
    setup.draft("a\nb\nc");
    setup.fit();
    let moved = setup.view(true);
    assert_ne!(moved, view);
    // The event that moved it, then a frame of it, then not yet half a second.
    setup.reading.look(&moved, false, setup.now);
    setup.now += READ_AFTER;
    setup.reading.look(&moved, false, setup.now);
    assert_eq!(setup.reading.lines(), (0, 2), "no frame showed it there");
    setup.reading.look(&moved, true, setup.now);
    setup.now += READ_AFTER.checked_sub(Duration::from_millis(1)).unwrap();
    setup.reading.look(&moved, false, setup.now);
    assert_eq!(setup.reading.lines(), (0, 2));
    setup.now += Duration::from_millis(1);
    setup.reading.look(&moved, false, setup.now);
    assert!(setup.reading.allows());
}

/// The room fits the window that carries the keys' row. In a lower second window the request's rows may
/// be out of view, and in no window but the first do rows count as read.
#[test]
fn a_second_window_has_the_same_room_and_reads_nothing() {
    for lower in [true, false] {
        let mut setup = setup((40, 80), "ls\npwd");
        let first = setup.carrier().unwrap();
        let second = setup.editor.split_window(Way::Down, false).unwrap();
        // The border between them, up or down.
        let by = if lower { 8 } else { -8 };
        setup.editor.select_window(first);
        setup.editor.resize_window(Way::Down, by).unwrap();
        assert_eq!(setup.carrier(), Some(first));
        let rows = |setup: &Setup, id| setup.editor.regions(id).unwrap().text.rows;
        assert_eq!(rows(&setup, second) < rows(&setup, first), lower);
        setup.fit();
        setup.assert_at_keys("the first");
        let room = setup.room();
        // The second, once selected, carries the keys. Before the room is fitted to it, what it does
        // not show whole above them is not in view, and so is not read.
        setup.editor.select_window(second);
        assert_eq!(setup.carrier(), Some(second));
        let its = setup.editor.regions(second).unwrap();
        let seen = super::super::uncovered(&setup.editor, setup.transcript, its);
        let view = setup.view(true);
        assert_eq!(view.window, Some(second));
        assert!(view.rows.iter().all(|row| row.at < seen), "{view:?}");
        // Its first row at its top, a lower one shows none of the request's.
        setup.editor.scroll_view(second, -200);
        let shown = setup.view(true).rows.len();
        assert_eq!(shown, if lower { 0 } else { 2 });
        setup.seen();
        assert_eq!(setup.reading.lines(), (shown, 2));
        assert_eq!(setup.reading.allows(), !lower);
        assert!(setup.fit());
        assert_ne!(setup.room(), room);
        setup.assert_at_keys("the second");
        setup.seen();
        assert!(setup.reading.allows());
    }
}

#[test]
fn a_request_that_goes_takes_its_room_and_leaves_the_conversation() {
    let mut setup = setup((30, 80), "ls");
    setup.put_above(4);
    setup.fit();
    let window = setup.carrier().unwrap();
    let its = setup.natives.map.get_mut(&KEY).unwrap();
    for part in [Part::Title, Part::Body] {
        put_tail(&mut setup.editor, its, part, String::new(), Vec::new());
    }
    assert!(!setup.fit());
    let shown = setup.editor.buffer(setup.transcript).unwrap();
    assert!(!shown.display().has_blocks());
    assert_eq!(setup.editor.window_by_id(window).unwrap().scroll().start, 0);
}

#[test]
fn a_hidden_drafts_pill_lies_over_no_row_of_the_request() {
    let mut setup = setup((30, 80), "ls\npwd");
    setup.draft("a draft");
    (setup.editor).set_dock_hidden(setup.transcript, DockSlot::Composer, true);
    setup.fit();
    let window = setup.carrier().unwrap();
    let (bottom, first) = setup.last_row(window);
    // Its row and one between.
    assert_eq!((bottom, first), (setup.seen_px(window) - 20, true));
}

/// The room is no text: an agent's or a copy's text of the transcript is as without it.
#[test]
fn the_room_is_no_text() {
    let mut setup = setup((30, 80), "ls");
    let text = |setup: &Setup| {
        let buffer = setup.editor.buffer(setup.transcript).unwrap();
        (buffer.text().to_string(), buffer.revision())
    };
    let before = text(&setup);
    assert!(setup.fit());
    assert_eq!(text(&setup), before);
    let mut screen = Screen::default();
    setup
        .editor
        .screen_of(setup.carrier().unwrap(), &mut screen);
    let keys = screen.rows().iter().filter_map(|row| row.block);
    assert_eq!(keys.map(|block| block.key).collect::<Vec<_>>(), [ROOM]);
}

/// Whether a title is in view goes by the pixels of the rows above it, as a room is less than a row and
/// a picture is many: else the line said again what the title right above it says, or neither named it.
#[test]
fn a_title_is_in_view_by_the_pixels_of_what_is_above_it() {
    let questions = Block::questions(&[
        asked("Which part?", &["All", "One"], false),
        asked("Which way?", &["This", "That"], false),
    ]);
    // Nothing above it, rooms and pictures, and rooms alone, as below the person's words.
    for heights in [&[][..], &[4, 135], &[4, 7]] {
        for block in [None, questions.as_ref()] {
            let mut setup = setup((30, 80), "ls");
            if let Some(block) = block {
                let its = setup.natives.map.get_mut(&KEY).unwrap();
                put_title(&mut setup.editor, its, block, ((1, 1), 79));
                put_tail(
                    &mut setup.editor,
                    its,
                    Part::Body,
                    String::new(),
                    Vec::new(),
                );
            }
            setup.put_above(60);
            let native = &setup.natives.map[&KEY];
            let text = setup.editor.buffer(setup.transcript).unwrap().text();
            let title = super::super::super::head::first(native);
            let last = text.offset_to_point(title).row - 1;
            let rooms: Vec<Picture> = (heights.iter().cycle().zip(1..))
                .take(if heights.is_empty() { 0 } else { 12 })
                .map(|(&height, key)| Picture {
                    line: last - 26 + 2 * usize::try_from(key).unwrap(),
                    height,
                    key,
                })
                .collect();
            let set = setup.editor.set_blocks(setup.transcript, 0..last, &rooms);
            assert_eq!(set, !rooms.is_empty());
            let window = setup.carrier().unwrap();
            let seen = setup.seen_px(window);
            let (mut shown, mut lowest) = (0, false);
            for top in 0..last + 1 {
                let start = (setup.editor.buffer(setup.transcript).unwrap().text()).line_start(top);
                let view = oso_core::window::Scroll { start, left: 0 };
                super::super::super::head::put(&mut setup.editor, window, start, view);
                let mut screen = Screen::default();
                setup.editor.screen_of(window, &mut screen);
                let bottom = (screen.rows().iter())
                    .position(|row| row.block.is_none() && row.start == title)
                    .and_then(|at| screen.span_px(at..at + 1))
                    .map(|(top, height)| top + i64::from(height));
                let wanted = bottom.is_some_and(|bottom| bottom <= seen);
                let says = refused::title_shows(&setup.editor, &setup.natives.map[&KEY]);
                assert_eq!(says, wanted, "{heights:?} from {top}: {bottom:?} of {seen}");
                shown += usize::from(says);
                lowest |= bottom.is_some_and(|bottom| bottom <= seen && bottom + 10 > seen);
            }
            assert!(shown > 0 && shown < last, "{heights:?}: {shown}");
            // A picture goes out of view at once, and may pass over that place.
            assert!(
                lowest || heights.contains(&135),
                "{heights:?}: the last row in view"
            );
        }
    }
}
