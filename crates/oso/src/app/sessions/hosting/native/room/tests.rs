//! The room around the person's words and below headings (ADR 0354, step 4): which lines have it as
//! rows come, grow, fold and are drawn again, and how the view, point and a click go past it.
//!
//! Must not depend on: the app's window, a process or the syntax threads.

use oso_core::buffer::BufferId;
use oso_core::command::{Args, Ctx};
use oso_core::frame::{FrameSize, PixelGrid};
use oso_core::window::Screen;
use serde_json::{Value, json};

use super::super::draw;
use super::super::markdown::tests::native;
use super::*;
use crate::sessions::driver::claude::wire::parse;

/// A room of the person's words, and one of a heading, at a scale of 1.
const SAID: (u32, u64) = (3, SAID_ROOM);
const HEADING: (u32, u64) = (4, BARE_ROOM);

struct Setup {
    editor: Editor,
    native: Native,
}

impl Setup {
    /// A session in a window of `rows` rows of 20 pixels.
    fn new(rows: usize) -> Self {
        let mut editor = Editor::default();
        editor.set_frame_size(FrameSize { rows, columns: 60 });
        editor.set_pixel_grid(PixelGrid::new(10.0, 20.0));
        let id = editor.add_native_session_buffer("*claude: s*");
        editor.show(id);
        editor.set_wraps(id, true);
        let mut native = native(id);
        let _ = native.rows.set_width(58);
        Self { editor, native }
    }

    fn id(&self) -> BufferId {
        self.native.buffer
    }

    fn feed(&mut self, line: &Value) {
        let changes = self.native.rows.apply(parse(line.to_string().as_bytes()));
        draw(&mut self.editor, &mut self.native, changes);
    }

    /// The person's message, which oso sent and the CLI replays.
    fn says(&mut self, text: &str) {
        let _ = self.native.rows.sent(text);
        self.feed(&json!({"type": "user", "isReplay": true, "message": {"content": text}}));
    }

    /// The model's message `id`, of the one block `block`.
    fn model(&mut self, id: &str, block: &Value) {
        let message = json!({"id": id, "content": [block]});
        self.feed(&json!({"type": "assistant", "message": message}));
    }

    fn replies(&mut self, id: &str, text: &str) {
        self.model(id, &json!({"type": "text", "text": text}));
    }

    fn calls(&mut self, id: &str) {
        let input = json!({"command": "ls"});
        let call = json!({"type": "tool_use", "id": id, "name": "Bash", "input": input});
        self.model(id, &call);
        let result = json!({"type": "tool_result", "tool_use_id": id, "content": "ok"});
        self.feed(&json!({"type": "user", "message": {"content": [result]}}));
    }

    fn ends(&mut self) {
        self.feed(&json!({"type": "result", "subtype": "success", "duration_ms": 3000}));
    }

    fn text(&self) -> String {
        (self.editor.buffer(self.id()).unwrap().text()).to_string()
    }

    /// Each block below a line: the line it is below, its height and its key, in a window that
    /// shows the whole transcript.
    fn rooms(&self) -> Vec<(String, (u32, u64))> {
        let mut screen = Screen::default();
        self.editor
            .screen_of(self.editor.window().id(), &mut screen);
        let text = self.text();
        assert_eq!((screen.rows()[0].start, screen.vscroll()), (0, 0));
        assert_eq!(screen.rows().last().unwrap().end, text.len());
        (screen.rows().iter())
            .filter_map(|row| {
                let key = row.block?.key;
                // The row is where its line's last one ends, past the break.
                let end = row.end - usize::from(text[..row.end].ends_with('\n'));
                let start = text[..end].rfind('\n').map_or(0, |at| at + 1);
                Some((text[start..end].to_owned(), (row.height, key)))
            })
            .collect()
    }

    /// The rooms are `wanted`, and what setting each row's anew gives.
    fn assert_rooms(&mut self, wanted: &[(&str, (u32, u64))]) {
        let rooms = self.rooms();
        let shown: Vec<_> = (rooms.iter())
            .map(|(line, room)| (line.as_str(), *room))
            .collect();
        assert_eq!(shown, wanted, "{}", self.text());
        self.assert_as_new();
    }

    fn assert_as_new(&mut self) {
        let before = self.rooms();
        let lines = self.text().lines().count() + 1;
        self.editor.set_blocks(self.native.buffer, 0..lines, &[]);
        let scale = self.native.room;
        set_all(&mut self.editor, &mut self.native, scale);
        assert_eq!(before, self.rooms(), "{}", self.text());
    }
}

/// A window that shows all of a test's transcript.
const WHOLE: usize = 200;

impl Setup {
    /// The lines drawn larger.
    fn titles(&self) -> Vec<String> {
        let display = self.editor.buffer(self.id()).unwrap().display();
        (self.text().lines().enumerate())
            .filter(|(line, _)| display.line_scaled(*line))
            .map(|(_, line)| line.trim().to_owned())
            .collect()
    }

    fn streams(&mut self, event: &Value) {
        self.feed(&json!({"type": "stream_event", "api_message_id": "m", "event": event}));
    }

    fn grows(&mut self, text: &str) {
        let delta = json!({"type": "text_delta", "text": text});
        self.streams(&json!({"type": "content_block_delta", "index": 0, "delta": delta}));
    }
}

#[test]
fn a_replys_level_1_headings_alone_are_drawn_larger() {
    let mut setup = Setup::new(WHOLE);
    setup.says("# Mine");
    let text = "# One\n\ntext\n\n## Two\n\n> # Quoted\n\n```\n# code\n```\n\n#\n\n#tag\n\n\
                #  `Code` alone\n\n- # item\n\n# 日本語の見出し";
    setup.replies("a", text);
    assert_eq!(
        setup.titles(),
        ["One", "Code alone", "日本語の見出し"],
        "{}",
        setup.text()
    );
    // One drawn again as another text, whose start is the same.
    setup.ends();
    let titles = setup.titles();
    let changes = setup.native.rows.toggle_turn(0);
    draw(&mut setup.editor, &mut setup.native, changes);
    let changes = setup.native.rows.toggle_turn(0);
    draw(&mut setup.editor, &mut setup.native, changes);
    assert_eq!(setup.titles(), titles);
}

#[test]
fn a_heading_that_streams_is_larger_once_its_line_ends_and_stays_so() {
    let mut setup = Setup::new(WHOLE);
    setup.streams(&json!({"type": "message_start", "message": {"id": "m"}}));
    let block = json!({"type": "text", "text": ""});
    setup.streams(&json!({"type": "content_block_start", "index": 0, "content_block": block}));
    let text = "# One\n\ntext\n\n## Two\n\n# Three\n\n#tag\n\nend\n";
    for at in 0..text.len() {
        setup.grows(&text[at..=at]);
        let whole = &text[..=at];
        let wanted: Vec<&str> = (["# One\n", "# Three\n"].iter())
            .filter(|line| whole.contains(**line))
            .map(|line| line[2..].trim_end())
            .collect();
        assert_eq!(setup.titles(), wanted, "{whole:?}: {}", setup.text());
    }
    setup.replies("m", text);
    assert_eq!(setup.titles(), ["One", "Three"]);
}

fn run(editor: &mut Editor, name: &str) {
    let registry = crate::commands::registry();
    let id = registry.lookup(name).unwrap();
    // At an end it says so.
    let _ = registry.execute(id, &mut Ctx::new(editor), Args::NONE);
    editor.follow_cursor();
}

#[test]
fn a_message_has_room_above_and_below_and_the_first_none_above() {
    let mut setup = Setup::new(WHOLE);
    setup.says("One");
    setup.assert_rooms(&[("〉One", SAID)]);
    // Set apart by a blank line of its own.
    setup.replies("a", "Yes.");
    setup.says("Two\n\nlines");
    let two = [("〉One", SAID), ("", SAID), ("  lines", SAID)];
    setup.assert_rooms(&two);
    // After a turn's result, which ends with the blank line: the message has none of its own.
    setup.replies("b", "No.");
    setup.ends();
    assert!(!setup.native.rows.gap_next());
    setup.says(&"word ".repeat(40));
    let rooms = setup.rooms();
    assert_eq!(rooms.len(), 5, "{rooms:?}");
    assert_eq!((rooms[3].0.as_str(), rooms[3].1), ("", SAID));
    assert!(rooms[4].0.starts_with("〉word word"), "below its last row");
    setup.assert_as_new();
}

#[test]
fn a_message_being_sent_has_the_room_its_row_will_have() {
    for ended in [false, true] {
        let mut setup = Setup::new(WHOLE);
        setup.says("One");
        setup.replies("a", "Yes.");
        if ended {
            setup.ends();
        }
        let before = setup.rooms();
        let _ = setup.native.rows.sent("Two");
        let _ = setup.native.rows.sent("Three\nlines");
        draw(&mut setup.editor, &mut setup.native, []);
        assert!(setup.text().contains("… Two\n"), "{}", setup.text());
        let heights = |setup: &Setup| -> Vec<_> {
            (setup.rooms().into_iter())
                .map(|(_, (height, _))| height)
                .collect()
        };
        let sending = heights(&setup);
        assert_eq!(sending.len(), before.len() + 4);
        // No band is behind it yet, nor behind its room.
        let last = setup.rooms().split_off(before.len());
        assert!(
            last.iter().all(|(_, room)| *room == (3, BARE_ROOM)),
            "{last:?}"
        );
        setup.assert_as_new();
        setup.feed(&json!({"type": "user", "isReplay": true, "message": {"content": "Two"}}));
        assert_eq!(heights(&setup), sending);
        let said = &setup.rooms()[before.len()..][..2];
        assert!(said.iter().all(|(_, room)| *room == SAID), "{said:?}");
        setup.assert_as_new();
        // One that is not confirmed is a note, and leaves none.
        let changes = setup.native.rows.sending_ended(false);
        draw(&mut setup.editor, &mut setup.native, changes);
        assert_eq!(heights(&setup), sending[..sending.len() - 2]);
        setup.assert_as_new();
    }
}

#[test]
fn a_heading_has_room_below_it_whatever_its_words_are() {
    let mut setup = Setup::new(WHOLE);
    setup.replies(
        "a",
        "# One\ntext\n\n## `code()`\n\n- item\n> ### Quoted\n\n**Strong**\n\n```\n# not\n```\n#5 is no heading",
    );
    let wanted = [
        ("  One", HEADING),
        ("  code()", HEADING),
        ("  │ Quoted", HEADING),
    ];
    setup.assert_rooms(&wanted);
}

#[test]
fn a_reply_that_streams_keeps_the_rooms_above_it_and_has_its_own_at_each_piece() {
    let mut setup = Setup::new(WHOLE);
    setup.says("Go");
    let event =
        |event: Value| json!({"type": "stream_event", "api_message_id": "m", "event": event});
    setup.feed(&event(
        json!({"type": "message_start", "message": {"id": "m"}}),
    ));
    setup.feed(&event(json!({"type": "content_block_start", "index": 0,
        "content_block": {"type": "text", "text": ""}})));
    let text = "## First\n\nSome words\nof `it`.\n\n| a | b |\n|---|---|\n| c | d |\n\n## `Second`\n\nThe end.\n";
    for piece in text.as_bytes().chunks(3) {
        let piece = std::str::from_utf8(piece).unwrap();
        setup.feed(&event(json!({"type": "content_block_delta", "index": 0,
            "delta": {"type": "text_delta", "text": piece}})));
        assert_eq!(setup.rooms()[0], ("〉Go".to_owned(), SAID));
        setup.assert_as_new();
    }
    let wanted = [("〉Go", SAID), ("  First", HEADING), ("  Second", HEADING)];
    setup.assert_rooms(&wanted);
}

#[test]
fn a_turn_that_opens_and_folds_leaves_each_room_where_it_was() {
    let mut setup = Setup::new(WHOLE);
    setup.says("One");
    setup.replies("a", "# Plan\n\nText.");
    setup.calls("b");
    setup.replies("c", "## Done");
    setup.ends();
    setup.says("Two");
    let wanted = [
        ("〉One", SAID),
        ("  Plan", HEADING),
        ("  Done", HEADING),
        ("", SAID),
        ("〉Two", SAID),
    ];
    let folded = setup.text();
    setup.assert_rooms(&wanted);
    for _ in 0..2 {
        let changes = setup.native.rows.toggle_turn(0);
        assert!(!changes.is_empty());
        draw(&mut setup.editor, &mut setup.native, changes);
        setup.assert_rooms(&wanted);
        let changes = setup.native.rows.toggle_turns();
        draw(&mut setup.editor, &mut setup.native, changes);
        setup.assert_rooms(&wanted);
    }
    assert_eq!(setup.text(), folded);
}

#[test]
fn another_scale_sets_every_room_again_in_whole_pixels() {
    let mut setup = Setup::new(WHOLE);
    setup.says("One");
    setup.replies("a", "# Plan");
    setup.ends();
    setup.says("Two");
    for (scale, said, heading) in [(2.0, 6, 8), (1.5, 5, 6), (1.0, 3, 4)] {
        set_all(&mut setup.editor, &mut setup.native, Scale(scale));
        let (said, heading) = ((said, SAID_ROOM), (heading, BARE_ROOM));
        setup.assert_rooms(&[
            ("〉One", said),
            ("  Plan", heading),
            ("", said),
            ("〉Two", said),
        ]);
    }
}

/// Twelve turns in a window of twelve rows: more than it shows.
fn long() -> Setup {
    let mut setup = Setup::new(12);
    for turn in 0..12 {
        setup.says(&format!("Say {turn}"));
        setup.replies(&format!("m{turn}"), &format!("# Head {turn}\n\nWords."));
        setup.ends();
    }
    setup
}

#[test]
fn point_goes_from_line_to_line_and_a_click_and_the_view_count_the_rooms() {
    let mut setup = long();
    let window = setup.editor.window().id();
    let text = setup.text();
    let lines = text.matches('\n').count();
    let line = |editor: &Editor| {
        let at = editor.window().selections.primary().cursor;
        text[..at].matches('\n').count()
    };
    // `C-n` goes over every line once, and `C-p` back.
    run(&mut setup.editor, "beginning-of-buffer");
    for at in 0..lines {
        assert_eq!(line(&setup.editor), at);
        run(&mut setup.editor, "next-line");
    }
    for at in (0..=lines).rev() {
        assert_eq!(line(&setup.editor), at);
        run(&mut setup.editor, "previous-line");
    }
    // `C-v` leaves no row out: the next view starts at or before the end of the one before.
    let mut screen = Screen::default();
    let mut end = 0;
    for _ in 0..lines {
        setup.editor.screen_of(window, &mut screen);
        assert!(screen.rows()[0].start <= end, "{end}");
        // No row is left out between two, and each is where the one before ends.
        for pair in screen.rows().windows(2) {
            assert_eq!(pair[1].start, pair[0].end);
            assert_eq!(pair[1].top, pair[0].top + pair[0].height);
        }
        let height = i64::from(20 * setup.editor.regions(window).unwrap().text.rows as u32);
        let whole = |index: usize| {
            let (top, tall) = screen.span_px(index..index + 1).unwrap();
            top + i64::from(tall) <= height
        };
        end = (0..screen.rows().len())
            .filter(|index| whole(*index))
            .map(|index| screen.rows()[index].end)
            .max()
            .unwrap();
        // A click on each row puts point on its line; on a room, on the line it is below.
        for index in (0..screen.rows().len()).filter(|index| whole(*index)) {
            let row = &screen.rows()[index];
            // A room's click goes to the line above, which the view then shows whole.
            let above = index.checked_sub(usize::from(row.block.is_some()));
            let shown = above.and_then(|above| screen.span_px(above..above + 1));
            if shown.is_none_or(|(top, _)| top < 0) {
                continue;
            }
            let (top, _) = screen.span_px(index..index + 1).unwrap();
            let y = u32::try_from(top + 1).unwrap();
            assert!(setup.editor.click_point(window, y, 1));
            assert_eq!(line(&setup.editor), row.line, "row {index}");
        }
        if end == text.len() {
            break;
        }
        run(&mut setup.editor, "scroll-up-command");
    }
    assert_eq!(end, text.len(), "the end came in view");
    // The end of the buffer is the last row, whole.
    run(&mut setup.editor, "beginning-of-buffer");
    run(&mut setup.editor, "end-of-buffer");
    setup.editor.screen_of(window, &mut screen);
    assert_eq!(screen.rows().last().unwrap().end, text.len());
}

#[test]
fn the_wheel_goes_past_the_rooms_to_the_end_and_back_to_the_start() {
    let mut setup = long();
    let window = setup.editor.window().id();
    // The wheel goes down to the end and back to the start, a row or a part of one a step.
    run(&mut setup.editor, "beginning-of-buffer");
    let top = |editor: &Editor| {
        let mut screen = Screen::default();
        editor.screen_of(window, &mut screen);
        (screen.rows()[0].start, screen.vscroll())
    };
    let start = top(&setup.editor);
    let mut tops = vec![start];
    while setup.editor.scroll_view(window, 1) {
        tops.push(top(&setup.editor));
    }
    assert!(tops.is_sorted() && tops.len() > 30, "{tops:?}");
    let mut back = vec![top(&setup.editor)];
    while setup.editor.scroll_view(window, -1) {
        back.push(top(&setup.editor));
    }
    assert!(back.iter().rev().is_sorted(), "{back:?}");
    assert_eq!(back.last(), Some(&start));
    assert!(back.len().abs_diff(tops.len()) <= 1, "{back:?} {tops:?}");
}
