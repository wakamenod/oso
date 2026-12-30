//! Tests of what a session in a window does, when that changes, and where it is said (ADR 0327).
//!
//! Must not depend on: the window, the renderer or a process.

use std::time::{Duration, Instant};

use oso_core::buffer::Mode;
use oso_core::editor::Editor;
use oso_core::frame::FrameSize;
use oso_core::window::DockSlot;

use super::super::NativeSessions;
use super::super::markdown::tests::native;
use super::super::status::status_event;
use super::{Clock, Doing, FRAME, Native, Pace, Place, Run, doing, next_of, runs, working};
use crate::sessions::driver::claude::wire::parse;
use crate::sessions::native::doing::How;

fn one() -> Native {
    let mut editor = Editor::default();
    native(editor.add_native_session_buffer("*claude: s*"))
}

fn take(native: &mut Native, line: &str) {
    native.rows.apply(parse(line.as_bytes()));
}

const PROMPT: &str = r#"{"type":"user","isReplay":true,"message":{"content":"Go"}}"#;
const CALL: &str = r#"{"type":"assistant","message":{"id":"m","content":[
    {"type":"tool_use","id":"t","name":"Bash","input":{"command":"ls"}}]}}"#;
const RESULT: &str = r#"{"type":"result","subtype":"success","is_error":false,"duration_ms":4200,
    "total_cost_usd":0.2,"terminal_reason":"completed"}"#;

#[test]
fn a_session_does_what_its_state_says() {
    let mut native = one();
    let now = Instant::now();
    let does = |native: &Native, run| doing(native, false, run, now);
    assert_eq!(does(&native, Run::Starting), Some(Doing::Starting));
    assert_eq!(does(&native, Run::Running), None, "no turn yet");

    assert_eq!(native.rows.sent("Go"), None, "none passed");
    take(&mut native, PROMPT);
    take(&mut native, CALL);
    native.composing.busy = true;
    native.composing.turn_since = now.checked_sub(Duration::from_millis(92_300));
    let running = Doing::Running {
        seconds: 92,
        what: Some("Bash".to_owned()),
        steered: false,
    };
    assert_eq!(does(&native, Run::Running), Some(running));
    // Its request's line says that it waits.
    assert_eq!(doing(&native, true, Run::Running, now), None);

    take(&mut native, RESULT);
    native.composing.busy = false;
    // Also once its process ended, as its transcript says it nowhere else.
    for run in [Run::Running, Run::Ended] {
        let Some(Doing::Ended(end)) = does(&native, run) else {
            panic!("a turn ended");
        };
        assert_eq!((end.how, end.millis), (How::Done, Some(4200)));
    }
    native.rows.note("a note");
    assert!(does(&native, Run::Running).is_some(), "no message came");
    assert_eq!(native.rows.sent("Go"), None, "none passed");
    take(&mut native, PROMPT);
    assert_eq!(does(&native, Run::Ended), None, "the next message came");
}

#[test]
fn a_running_turn_changes_with_each_second_or_minute() {
    let mut native = one();
    let now = Instant::now();
    native.composing.busy = true;
    native.composing.turn_since = now.checked_sub(Duration::from_millis(92_300));
    let running = doing(&native, false, Run::Running, now).unwrap();
    let after = |every| next_of(&native, &running, every, now).map(|due| due - now);
    assert_eq!(after(1), Some(Duration::from_millis(700)));
    assert_eq!(after(60), Some(Duration::from_millis(27_700)));
    assert_eq!(next_of(&native, &Doing::Starting, 1, now), None);
    assert_eq!(
        (working(0), working(1)),
        ("working".into(), "working 1m".into())
    );
}

/// The row says it while the window follows the end, over the composer or, with that hidden, over the
/// footer; scrolled up, the header does; in no window, nothing.
#[test]
fn it_is_said_where_the_composer_is() {
    let mut editor = Editor::default();
    editor.set_frame_size(FrameSize {
        rows: 30,
        columns: 100,
    });
    let before = editor.window().buffer();
    let host = editor.add_native_session_buffer("*claude: s*");
    let input = editor.add_internal_buffer("*compose: s*".to_owned(), Mode::Composer);
    editor.set_dock(host, DockSlot::Composer, Some(input));
    assert_eq!(Place::of(&editor, host), None);
    editor.show(host);
    assert_eq!(Place::of(&editor, host), Some(Place::Row));
    for row in 0..80 {
        let end = editor.buffer(host).unwrap().text().len();
        editor.replace_native_rows(host, end..end, &format!("row {row}\n"), &[]);
    }
    assert_eq!(Place::of(&editor, host), Some(Place::Row), "at its end");
    let window = editor.window().id();
    editor.scroll_view(window, -10);
    assert_eq!(Place::of(&editor, host), Some(Place::Header), "scrolled up");
    editor.scroll_view(window, 100);
    assert_eq!(Place::of(&editor, host), Some(Place::Row), "back there");
    editor.set_dock_hidden(host, DockSlot::Composer, true);
    assert_eq!(Place::of(&editor, host), Some(Place::Row), "hidden");
    editor.scroll_view(window, -10);
    assert_eq!(Place::of(&editor, host), Some(Place::Header), "and up");
    editor.show(before);
    assert_eq!(Place::of(&editor, host), None);
}

/// Each event a session's stream brings asks for its word of `*Spaces*`, a compaction's too; it is
/// said when settled, and a session not native has none.
#[test]
fn a_native_sessions_word_is_what_its_stream_says_it_does() {
    let mut editor = Editor::default();
    let buffer = editor.add_native_session_buffer("*claude: s*");
    let mut natives = NativeSessions::default();
    natives.map.insert(1, native(buffer));
    let event = |natives: &mut NativeSessions, line: &str| {
        let native = natives.map.get_mut(&1).unwrap();
        status_event(native, &parse(line.as_bytes()));
        take(native, line);
    };
    let says = |natives: &NativeSessions| natives.word(1);
    assert_eq!(natives.word(2), None, "not native");
    assert_eq!(says(&natives).as_deref(), Some(""));
    let now = Instant::now();
    assert!(!natives.settle_words(now), "nothing to say");

    event(
        &mut natives,
        r#"{"type":"system","subtype":"status","status":"compacting"}"#,
    );
    assert!(natives.settle_words(now));
    assert_eq!(says(&natives).as_deref(), Some("compacting"));
    assert_eq!(natives.words_due(), None);
    event(&mut natives, CALL);
    let second = now + Duration::from_secs(1);
    assert_eq!(natives.words_due(), Some(second));
    assert!(!natives.settle_words(now));
    assert!(natives.settle_words(second));
    assert_eq!(says(&natives).as_deref(), Some("Bash"));

    // Its process ended in the middle of the call: the next one's begins with none.
    let native = natives.map.get_mut(&1).unwrap();
    native.status.new_process();
    assert_eq!(says(&natives).as_deref(), Some(""));
    assert_eq!(natives.words_due(), None);
}

/// The marks of calls turn while the turn runs, and stand still while a request waits, a turn is
/// interrupted, or none runs.
#[test]
fn a_transcripts_marks_turn_while_its_turn_runs_and_nothing_waits() {
    let mut native = one();
    assert!(!runs(&native, false, Run::Running), "no turn");
    native.composing.busy = true;
    assert!(runs(&native, false, Run::Running));
    assert!(!runs(&native, true, Run::Running), "a request waits");
    for run in [Run::Starting, Run::Ended] {
        assert!(!runs(&native, false, run), "{run:?}");
    }

    let mut natives = NativeSessions::default();
    let host = native.buffer;
    natives.map.insert(7, native);
    assert_eq!(natives.turning(host), None, "no frame said that it runs");
    natives.map.get_mut(&7).unwrap().composing.runs = true;
    assert_eq!(natives.turning(host), Some(0));
    natives.pace.frame = Some(13);
    assert_eq!(natives.turning(host), Some(3));
    natives.pace.clock.set_spinner(false);
    assert_eq!(natives.turning(host), None, "`[sessions] spinner = false`");
}

/// Only a frame that showed marks which turn asks for the next: with none in view, or in a hidden
/// window, nothing is due.
#[test]
fn marks_wake_oso_only_while_they_are_in_view() {
    let (mut pace, spaces, t) = (Pace::default(), Clock::default(), Instant::now());
    let before = |pace: &mut Pace, runs, hidden, now| {
        pace.before_frame(&spaces, (false, runs), None, (hidden, now));
    };
    before(&mut pace, true, false, t);
    assert_eq!((pace.frame, pace.due), (None, None), "none in view yet");
    pace.after_frame(true, t);
    assert_eq!(pace.due, Some(t + FRAME));
    for at in 0..3 {
        let now = t + FRAME * (at + 1);
        before(&mut pace, true, false, now);
        assert_eq!(pace.frame, Some(at as usize));
        pace.after_frame(true, now);
        assert_eq!(pace.due, Some(now + FRAME), "one frame a step");
    }
    let later = t + FRAME * 4;
    // Scrolled out of view: the frame that shows none asks for one more at most.
    before(&mut pace, true, false, later);
    pace.after_frame(false, later);
    before(&mut pace, true, false, later + FRAME);
    assert_eq!((pace.frame, pace.due), (None, None));
    // The turn ended, or a request came, in the frame that shows them last.
    pace.after_frame(true, later);
    before(&mut pace, false, false, later);
    assert_eq!((pace.frame, pace.due), (None, None));
    pace.after_frame(true, later);
    before(&mut pace, true, true, later);
    assert_eq!((pace.frame, pace.due), (None, None), "a hidden window");
}

/// The marks are in step with the row above the composer and with `*Spaces*`, and add no frame of
/// their own.
#[test]
fn marks_turn_in_step_with_the_others() {
    let t = Instant::now();
    let (mut pace, mut spaces) = (Pace::default(), Clock::default());
    assert_eq!(spaces.frame(t), Some(0));
    let now = t + FRAME * 3 + Duration::from_millis(10);
    pace.before_frame(&spaces, (true, true), None, (false, now));
    assert_eq!(pace.frame, Some(3));
    let due = pace.due;
    pace.after_frame(true, now + Duration::from_millis(5));
    assert_eq!((due, pace.due), (Some(t + FRAME * 4), Some(t + FRAME * 4)));
}
