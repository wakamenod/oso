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
use super::{Doing, Native, Place, Run, doing, next_of, working};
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

/// The row says it while the composer floats and the window follows the end; scrolled up or with
/// the composer hidden, the header does; in no window, nothing.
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
    assert_eq!(Place::of(&editor, host), Some(Place::Header));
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
