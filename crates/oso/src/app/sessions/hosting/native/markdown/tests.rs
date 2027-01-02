//! A native session's replies highlighted once whole: what is opened, which reports count,
//! where their runs go, and what font-lock, a failure and a session gone do.
//!
//! Must not depend on: the syntax threads or a process: a stand-in takes the opens, and reports are made by hand.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use oso_core::buffer::{Buffer, BufferId, Verdict};
use oso_core::editor::Editor;
use oso_core::rope::Rope;
use oso_core::syntax::{Highlight, Highlights};
use oso_syntax::{Failure, Outcome, Refused, Report};
use serde_json::json;

use super::super::composer::Composing;
use super::super::interrupting::SIGNALS;
use super::super::note::NativeState;
use super::super::{Native, NativeSessions, draw, put_tail};
use super::{MAX_OPEN, MAX_WAITING, Marks, Opener, reported, sync};
use crate::app::freer::Freer;
use crate::sessions::driver::Driver;
use crate::sessions::driver::claude::wire::parse;
use crate::sessions::native::interrupt::Interrupt;
use crate::sessions::native::placed::Placed;
use crate::sessions::native::render::Face;
use crate::sessions::native::rows::{Changes, Rows};

mod faces;

/// What the stand-in was told: opens with their text, and closes.
#[derive(Debug, Default)]
struct Told {
    opened: Vec<(u64, Verdict, String)>,
    shown: Vec<bool>,
    closed: Vec<u64>,
    /// Refuse every open so.
    refuse: Option<Refused>,
}

#[derive(Clone, Default)]
struct Stand(Rc<RefCell<Told>>);

impl Opener for Stand {
    fn open(&self, key: u64, verdict: Verdict, text: Rope, shown: bool) -> Result<(), Refused> {
        let mut told = self.0.borrow_mut();
        if let Some(refused) = told.refuse {
            return Err(refused);
        }
        told.opened.push((key, verdict, text.to_string()));
        told.shown.push(shown);
        Ok(())
    }

    fn close(&self, key: u64) {
        self.0.borrow_mut().closed.push(key);
    }
}

struct Setup {
    editor: Editor,
    natives: NativeSessions,
    freer: Freer,
    stand: Stand,
    buffer: BufferId,
}

const SESSION: u64 = 7;

/// A running native session over `buffer` with no rows yet, for other files' tests too.
pub(in crate::app::sessions::hosting::native) fn native(buffer: BufferId) -> Native {
    Native {
        driver: Driver::Claude,
        opencode: None,
        notice: None,
        tail: crate::sessions::native::tail::Tail::default(),
        sending: crate::app::sessions::hosting::native::sending::Drawn::default(),
        buffer,
        rows: Rows::new(PathBuf::from("/w")),
        placed: Placed::default(),
        widths: super::super::widths::Widths::default(),
        room: Default::default(),
        stream: None,
        first: false,
        spoke: true,
        ended: None,
        result: None,
        result_of: None,
        calls: Default::default(),
        pictures: Default::default(),
        signs: Default::default(),
        composing: Composing::starting(false),
        state: NativeState::Running,
        line: None,
        questions: None,
        control: None,
        interrupt: Interrupt::new(SIGNALS),
        commands: Default::default(),
        slash_rows: None,
        cli_id: None,
        moved: false,
        markdown: Marks::default(),
        status: Default::default(),
        todo: super::super::todo::TodoStrip::default(),
        told: Default::default(),
        unseen: false,
        mode: Default::default(),
        choice: Default::default(),
        remote: Default::default(),
        notes_after_past: None,
        resuming_for: Default::default(),
        remote_control: crate::app::sessions::hosting::native::remote::RemoteControl::default(),
        not_resumed: None,
        may_have_gone_on: false,
        cut: Default::default(),
        stopped_past: super::super::stopped::StoppedPast::None,
        earlier: Default::default(),
        side: Default::default(),
        turn: Default::default(),
        ran: Default::default(),
    }
}

fn setup() -> Setup {
    let mut editor = Editor::with_buffer(Buffer::from_text("*scratch*", ""));
    let buffer = editor.add_native_session_buffer("*claude: a*");
    editor.show(buffer);
    let mut natives = NativeSessions::default();
    natives.map.insert(SESSION, native(buffer));
    let stand = Stand::default();
    natives.replies.opener = Some(Box::new(stand.clone()));
    Setup {
        editor,
        natives,
        freer: Freer::start(),
        stand,
        buffer,
    }
}

impl Setup {
    /// Reads `lines` into the session's rows and draws what changed, as a batch is.
    fn feed(&mut self, lines: &[String]) {
        let native = self.natives.map.get_mut(&SESSION).expect("session");
        let mut changes = Changes::default();
        for line in lines {
            for change in native.rows.apply(parse(line.as_bytes())) {
                changes.add(change);
            }
        }
        draw(&mut self.editor, native, changes);
    }

    /// What follows the event: highlighting `on`, as `global-font-lock-mode` sets it, then
    /// opening what waits.
    fn sync(&mut self, on: bool) -> bool {
        self.editor.set_font_lock(on);
        let redraw = sync(&mut self.natives, &mut self.editor, &self.freer, on);
        let natives = &mut self.natives;
        natives.replies.fill(&mut natives.map, &self.editor);
        redraw
    }

    fn report(&mut self, key: u64, outcome: Outcome, done: bool) -> bool {
        let report = Report {
            buffer: key,
            epoch: 0,
            stamp: 1,
            revision: 0,
            outcome,
            done,
            defuns: None,
        };
        reported(&mut self.natives, &mut self.editor, &self.freer, report)
    }

    fn opened(&self) -> Vec<(u64, Verdict, String)> {
        self.stand.0.borrow().opened.clone()
    }

    fn at(&self, offset: usize) -> Option<Highlight> {
        let buffer = self.editor.buffer(self.buffer).expect("buffer");
        buffer
            .highlights()
            .and_then(|highlights| highlights.at(offset))
    }

    fn text(&self) -> String {
        self.editor
            .buffer(self.buffer)
            .expect("buffer")
            .text()
            .to_string()
    }
}

fn start(message: &str) -> String {
    let block = json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}});
    json!({"type": "stream_event", "api_message_id": message, "event": block}).to_string()
}

fn delta(message: &str, text: &str) -> String {
    let delta = json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": text}});
    json!({"type": "stream_event", "api_message_id": message, "event": delta}).to_string()
}

fn whole(message: &str, text: &str) -> String {
    json!({"type": "assistant", "message": {"id": message, "content": [{"type": "text", "text": text}]}})
        .to_string()
}

/// `text`'s highlights with `Keyword` over `range`.
fn reported_on(text: &str, range: std::ops::Range<usize>) -> Outcome {
    let mut highlights = Highlights::new(text.len());
    highlights.replace(range.clone(), [(range.len(), Some(Highlight::Keyword))]);
    Outcome::Highlights(highlights)
}

const REPLY: &str = "# Hi\nsome `x`";

#[test]
fn a_reply_is_opened_once_whole_and_its_runs_go_past_its_marks() {
    let mut setup = setup();
    setup.feed(&[start("m"), delta("m", "# Hi\nso")]);
    setup.sync(true);
    setup.feed(&[delta("m", "me `x`")]);
    setup.sync(true);
    assert!(setup.opened().is_empty(), "plain while it streams");
    assert_eq!(
        setup.text(),
        "  Hi\n  some `x`\n",
        "its last line as written"
    );
    // The whole message is what streamed: its last line ended.
    setup.feed(&[whole("m", REPLY)]);
    setup.sync(true);
    let opened = setup.opened();
    assert_eq!(opened.len(), 1);
    let (key, verdict, text) = opened[0].clone();
    assert_eq!((verdict, text.as_str()), (Verdict::Ordinary, REPLY));
    setup.sync(true);
    assert_eq!(setup.opened().len(), 1, "once");

    assert_eq!(setup.text(), "  Hi\n  some x\n");
    // What was hidden left its faces at once; the report's lie on the rest.
    assert_eq!(setup.at(2), Some(Highlight::SessionHeading));
    assert_eq!(setup.at(7), None);
    assert!(setup.report(key, reported_on(REPLY, 5..9), true));
    // Its indent is two bytes, and keeps its face, as does the heading.
    assert_eq!(setup.at(0), Some(Highlight::SessionQuiet));
    assert_eq!(setup.at(2), Some(Highlight::SessionHeading));
    assert_eq!(setup.at(3), Some(Highlight::SessionHeading));
    assert_eq!(setup.at(4), None, "a break has none");
    assert_eq!(
        setup.at(5),
        Some(Highlight::SessionQuiet),
        "the next line's mark"
    );
    assert_eq!(setup.at(7), Some(Highlight::Keyword), "the report's");
    assert_eq!(setup.at(12), Some(Highlight::SessionCode), "inline code");
    assert_eq!(setup.stand.0.borrow().closed, vec![key], "closed once done");
    assert!(setup.natives.replies.open.is_empty());
}

#[test]
fn only_the_done_report_of_the_key_it_waits_under_counts() {
    let mut setup = setup();
    setup.feed(&[whole("m", REPLY)]);
    setup.sync(true);
    let key = setup.opened()[0].0;
    assert!(
        !setup.report(key, reported_on(REPLY, 5..9), false),
        "not done"
    );
    assert_eq!(setup.at(7), None);
    // The row is drawn again, with another text: what was asked for it is stale.
    let other = "# Ho\nmore";
    setup.feed(&[whole("m2", other)]);
    let native = setup.natives.map.get_mut(&SESSION).expect("session");
    native.markdown.drawn(0);
    setup.sync(true);
    assert!(!setup.report(key, reported_on(REPLY, 5..9), true), "stale");
    assert_eq!(setup.at(7), None);
    let keys: Vec<u64> = setup.opened().iter().map(|(key, ..)| *key).collect();
    assert_eq!(keys.len(), 3, "row 0 again, and row 1: {keys:?}");
    assert!(!keys[1..].contains(&key));
}

#[test]
fn a_reply_that_fails_stays_plain_and_says_nothing() {
    let mut setup = setup();
    setup.feed(&[whole("m", REPLY)]);
    setup.sync(true);
    let key = setup.opened()[0].0;
    assert!(!setup.report(key, Outcome::Failed(Failure::TooSlow), false));
    assert_eq!(setup.at(7), None);
    let messages = setup.editor.messages_buffer();
    let said = setup
        .editor
        .buffer(messages)
        .map(|buffer| buffer.text().len());
    assert_eq!(said, Some(0), "nothing said");
    assert_eq!(setup.stand.0.borrow().closed, vec![key]);
    setup.sync(true);
    assert_eq!(setup.opened().len(), 1, "not tried again");
}

#[test]
fn highlights_that_do_not_fit_the_row_leave_it_plain() {
    let mut setup = setup();
    setup.feed(&[whole("m", REPLY)]);
    setup.sync(true);
    let key = setup.opened()[0].0;
    // Highlights of another text.
    assert!(!setup.report(key, reported_on("# H", 0..3), true));
    assert_eq!(setup.at(7), None);
}

#[test]
fn font_lock_off_closes_what_is_open_and_on_lays_faces_and_highlights_again() {
    let mut setup = setup();
    setup.feed(&[whole("m", REPLY)]);
    setup.sync(true);
    let key = setup.opened()[0].0;
    setup.report(key, reported_on(REPLY, 5..9), true);
    assert_eq!(setup.at(7), Some(Highlight::Keyword));
    // One more waits, and is open, when highlighting turns off.
    setup.feed(&[whole("m2", "two")]);
    setup.sync(true);
    let second = setup.opened()[1].0;

    assert!(!setup.sync(false), "the editor dropped them");
    assert_eq!(setup.at(7), None);
    assert!(setup.stand.0.borrow().closed.contains(&second));
    assert!(setup.natives.replies.opener.is_none(), "the handle goes");
    assert!(
        !setup.report(second, reported_on("two", 0..3), true),
        "closed"
    );

    // On again: the faces are laid at once, as a window shows the session, then every whole
    // reply is asked for, the newest first, once a handle is back.
    assert!(setup.sync(true), "a frame is due");
    assert_eq!(setup.at(0), Some(Highlight::SessionQuiet), "its mark");
    assert_eq!(setup.at(2), Some(Highlight::SessionHeading), "its heading");
    assert_eq!(setup.at(7), None, "the parse's once reported");
    assert_eq!(setup.natives.replies.waiting.len(), 2);
    setup.natives.replies.opener = Some(Box::new(setup.stand.clone()));
    setup.sync(true);
    let texts: Vec<String> = setup.opened()[2..]
        .iter()
        .map(|(.., text)| text.clone())
        .collect();
    assert_eq!(texts, ["two", REPLY]);
    let key = setup.opened()[3].0;
    setup.report(key, reported_on(REPLY, 5..9), true);
    assert_eq!(setup.at(7), Some(Highlight::Keyword));
}

#[test]
fn laid_faces_are_those_the_rows_were_drawn_with() {
    let mut setup = setup();
    let tool = json!({"type": "assistant", "message": {"id": "t", "content": [
        {"type": "tool_use", "id": "u1", "name": "Bash", "input": {"command": "ls"}}]}});
    setup.feed(&[
        whole("m", REPLY),
        tool.to_string(),
        whole("m2", "two\nlines"),
    ]);
    // A queued message's grey row at the end, as `draw_queue` puts it.
    let native = setup.natives.map.get_mut(&SESSION).expect("session");
    let queued = "  queued\n".to_string();
    let runs = vec![(queued.len(), Some(Face::Dim.highlight()))];
    assert!(put_tail(
        &mut setup.editor,
        native,
        crate::sessions::native::tail::Part::Queue,
        queued,
        runs
    ));
    // Its replies plain: none is reported.
    setup.natives.replies.opener = None;
    setup.sync(true);
    let drawn = setup
        .editor
        .buffer(setup.buffer)
        .and_then(Buffer::highlights)
        .cloned();
    setup.sync(false);
    setup.sync(true);
    let laid = setup
        .editor
        .buffer(setup.buffer)
        .and_then(Buffer::highlights)
        .cloned();
    let runs = |highlights: Option<Highlights>| -> Vec<Option<Highlight>> {
        let highlights = highlights.expect("highlights");
        (0..highlights.len()).map(|at| highlights.at(at)).collect()
    };
    assert_eq!(runs(laid), runs(drawn), "{}", setup.text());
}

#[test]
fn a_session_gone_closes_what_it_had_open() {
    let mut setup = setup();
    setup.feed(&[whole("m", REPLY)]);
    setup.sync(true);
    let key = setup.opened()[0].0;
    setup.natives.map.remove(&SESSION);
    setup.sync(true);
    assert_eq!(setup.stand.0.borrow().closed, vec![key]);
    assert!(setup.natives.replies.open.is_empty());
    assert!(!setup.report(key, reported_on(REPLY, 5..9), true));
}

#[test]
fn a_refused_reply_is_dropped_and_a_full_schedule_waits() {
    let mut setup = setup();
    setup.stand.0.borrow_mut().refuse = Some(Refused::MayHoldSecrets);
    setup.feed(&[whole("m", REPLY)]);
    setup.sync(true);
    assert!(setup.natives.replies.waiting.is_empty());
    let native = &setup.natives.map[&SESSION];
    assert!(native.markdown.keys.is_empty(), "never asked again");

    setup.stand.0.borrow_mut().refuse = Some(Refused::Full);
    setup.feed(&[whole("m2", "two")]);
    setup.sync(true);
    assert_eq!(setup.natives.replies.waiting.len(), 1, "waits for room");
    setup.stand.0.borrow_mut().refuse = None;
    setup.sync(true);
    assert!(
        setup.opened().is_empty(),
        "not offered again within a second"
    );
    // A second passes.
    setup.natives.replies.full_until = Some(std::time::Instant::now());
    setup.sync(true);
    assert_eq!(setup.opened().len(), 1);
}

#[test]
fn a_reply_drawn_again_closes_what_was_open_for_it() {
    let mut setup = setup();
    setup.feed(&[whole("m", REPLY)]);
    setup.sync(true);
    let key = setup.opened()[0].0;
    let native = setup.natives.map.get_mut(&SESSION).expect("session");
    native.markdown.drawn(0);
    setup.sync(true);
    assert_eq!(setup.stand.0.borrow().closed, vec![key], "closed at once");
    let opened = setup.opened();
    assert_eq!(opened.len(), 2, "opened again");
    assert_eq!(setup.natives.replies.open.len(), 1);
}

#[test]
fn rows_drawn_while_font_lock_is_off_keep_nothing_and_a_reply_whole_then_is_highlighted_on() {
    let mut setup = setup();
    setup.sync(false);
    setup.feed(&[start("m"), delta("m", "# Hi")]);
    for _ in 0..100 {
        setup.feed(&[delta("m", "!")]);
        setup.sync(false);
    }
    let marks = &setup.natives.map[&SESSION].markdown;
    assert!(marks.drawn.is_empty(), "looked at while off");
    assert_eq!(marks.streaming, vec![0]);
    setup.sync(true);
    assert!(setup.opened().is_empty(), "it still streams");
    setup.feed(&[whole("m", &format!("# Hi{}", "!".repeat(100)))]);
    setup.sync(true);
    assert_eq!(setup.opened().len(), 1, "whole, once on");
}

#[test]
fn a_reply_ranks_as_shown_only_while_its_row_is_on_screen() {
    let mut setup = setup();
    setup.feed(&[whole("m", REPLY)]);
    setup.sync(true);
    assert_eq!(setup.stand.0.borrow().shown, vec![true]);
    // Another buffer in the window: nothing of the session shows.
    let scratch = setup
        .editor
        .buffers()
        .map(|(id, _)| id)
        .find(|id| *id != setup.buffer);
    setup.editor.show(scratch.expect("scratch"));
    setup.feed(&[whole("m2", "two")]);
    setup.sync(true);
    assert_eq!(setup.stand.0.borrow().shown, vec![true, false]);
}

#[test]
fn turning_font_lock_on_asks_for_the_newest_of_sessions_on_screen_first_and_at_most_the_bound() {
    let mut setup = setup();
    setup.natives.replies.opener = None;
    let lines: Vec<String> = (0..MAX_WAITING)
        .map(|at| whole(&format!("m{at}"), &format!("r{at}")))
        .collect();
    setup.feed(&lines);
    // A second session, not shown, with more replies, as old.
    let hidden = setup.editor.add_native_session_buffer("*claude: b*");
    let mut native = native(hidden);
    let mut changes = Changes::default();
    for line in &lines {
        for change in native.rows.apply(parse(line.as_bytes())) {
            changes.add(change);
        }
    }
    draw(&mut setup.editor, &mut native, changes);
    setup.natives.map.insert(SESSION + 1, native);
    setup.sync(false);
    setup.sync(true);
    let waiting = &setup.natives.replies.waiting;
    assert_eq!(waiting.len(), MAX_WAITING);
    assert!(
        waiting.iter().all(|(session, ..)| *session == SESSION),
        "shown first"
    );
    assert_eq!(
        waiting.front().map(|(_, row, _)| *row),
        Some(MAX_WAITING - 1)
    );
    let hidden = &setup.natives.map[&(SESSION + 1)].markdown;
    assert!(hidden.keys.is_empty(), "nothing kept for what is not asked");
}

#[test]
fn at_most_a_few_are_open_the_newest_first_and_the_oldest_past_the_bound_stay_plain() {
    let mut setup = setup();
    let lines: Vec<String> = (0..6)
        .map(|at| whole(&format!("m{at}"), &format!("r{at}")))
        .collect();
    setup.feed(&lines);
    setup.sync(true);
    let texts: Vec<String> = setup
        .opened()
        .iter()
        .map(|(.., text)| text.clone())
        .collect();
    assert_eq!(texts.len(), MAX_OPEN);
    assert_eq!(texts, ["r5", "r4", "r3", "r2"]);
    // One done makes room for the next.
    let key = setup.opened()[0].0;
    setup.report(key, reported_on("r5", 0..2), true);
    setup.sync(true);
    assert_eq!(
        setup.opened().last().map(|(.., text)| text.as_str()),
        Some("r1")
    );

    let mut setup = self::setup();
    setup.natives.replies.opener = None;
    let lines: Vec<String> = (0..MAX_WAITING + 10)
        .map(|at| whole(&format!("m{at}"), &format!("r{at}")))
        .collect();
    setup.feed(&lines);
    setup.sync(true);
    let waiting = &setup.natives.replies.waiting;
    assert_eq!(waiting.len(), MAX_WAITING);
    assert_eq!(
        waiting.front().map(|(_, row, _)| *row),
        Some(MAX_WAITING + 9)
    );
    assert_eq!(waiting.back().map(|(_, row, _)| *row), Some(10));
}

#[test]
fn replies_a_slice_of_earlier_turns_draws_are_asked_for_after_those_that_wait() {
    use super::super::past::{draw_newest, draw_slice};
    let mut s = setup();
    // Nothing is opened: what waits is looked at.
    s.natives.replies.opener = None;
    s.sync(true);
    let native = s.natives.map.get_mut(&SESSION).expect("session");
    for n in 0..4 {
        let _ = native
            .rows
            .apply(parse(whole(&format!("m{n}"), REPLY).as_bytes()));
    }
    // The newest at once; the others wait, and are not asked for.
    draw_newest(&mut s.editor, native, 0, 0, Some(1));
    assert!(native.earlier.waits(2));
    s.sync(true);
    let waiting = |s: &Setup| -> Vec<usize> {
        (s.natives.replies.waiting.iter())
            .map(|(_, row, _)| *row)
            .collect()
    };
    assert_eq!(waiting(&s), [3]);
    // A slice's go after them, the newest first.
    let native = s.natives.map.get_mut(&SESSION).expect("session");
    while !native.earlier.is_empty() {
        draw_slice(&mut s.editor, native, &mut 1);
    }
    s.sync(true);
    assert_eq!(waiting(&s), [3, 2, 1, 0]);
}
