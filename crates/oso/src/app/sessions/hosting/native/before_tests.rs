//! Claude's streams as they are folded, drawn and told today: the "before" of ADR 0341's step 2,
//! which gives the stream's events other names and shapes. Each recorded stream, and each made one
//! for what no recording holds, is read a line at a time, folded by the app's own `folding`, and
//! drawn in a buffer. A snapshot says what each line came to: the rows it changed and as what they
//! are drawn, and what changed of all that is kept beside the rows.
//!
//! Must not depend on: a process, a window, a clock or how a type of the stream's events prints
//! itself. Only `reader` knows those types.
//!
//! - **A step-2 change leaves every snapshot and every fixture as it is.** It may change `reader`
//!   alone of this harness.
//! - Each line has a heading, `== 12 assistant`, with what its JSON says it is. What follows is
//!   only what the line changed.
//! - `say` gives the form of what is drawn: each line of it, and the columns of its faces.
//! - Not seen here: what `App` makes of what a line came to, the window, and a host's replay.

mod reader;
mod say;
mod session;

use self::reader::MAX_TEXT;
use self::session::{Before, CLOCK};
use crate::sessions::native::remote::Remote;

/// A line that answers `initialize`, with what `answer` holds.
fn initialized(answer: &str) -> String {
    format!(
        r#"{{"type":"control_response","response":{{"subtype":"success","request_id":"oso-0","response":{answer}}}}}"#
    )
}

/// What `lines` come to, each of `sent` sent just before the line that says it was taken.
fn whole(sent: &[&str], lines: &str) -> String {
    whole_of(Before::new(), sent, lines)
}

/// As [`whole`], of the session `before`.
fn whole_of(mut before: Before, sent: &[&str], lines: &str) -> String {
    let lines: Vec<&str> = lines.lines().collect();
    let mut lines = lines.as_slice();
    for text in sent {
        before.reads(&mut lines, Some(text));
        before.sends(text);
    }
    before.reads(&mut lines, None);
    before.whole()
}

#[test]
fn recorded_tools() {
    let sent = [
        "Do these in order with your tools, briefly: 1) Read notes.txt. 2) Use the Edit tool to \
         replace 'apple' with 'pear' in notes.txt. 3) Run the shell command: echo hello. 4) Run \
         the shell command: python3 -c 'print(1)'. If anything is denied, just say so in one line.",
        "Use the Agent tool (subagent_type general-purpose) with the prompt 'Count the lines of \
         notes.txt with the Read tool and answer with the number only.' Then tell me the number.",
        "In one sentence: what fruit is in notes.txt now? Think briefly first.",
    ];
    let lines = include_str!("../../../../sessions/native/fixtures/2.1.330/tools.jsonl");
    insta::assert_snapshot!(whole(&sent, lines));
}

#[test]
fn recorded_background() {
    let lines = include_str!("../../../../sessions/native/fixtures/2.1.332/background.jsonl");
    insta::assert_snapshot!(whole(&[], lines));
}

#[test]
fn recorded_status() {
    let lines = include_str!("../../../../sessions/native/fixtures/2.1.330/status.jsonl");
    let lines: Vec<&str> = lines.lines().collect();
    let mut lines = lines.as_slice();
    let mut before = Before::new();
    before.reads(&mut lines, Some("oso-1"));
    let (native, now) = (&mut before.native, before.now);
    let control = native.control.as_mut().expect("its control layer");
    assert_eq!(native.status.usage.ask(control, now), Some(1));
    before.reads(&mut lines, None);
    insta::assert_snapshot!(before.whole());
}

#[test]
fn recorded_remote() {
    let lines = include_str!("../../../../sessions/native/fixtures/2.1.330/remote.jsonl");
    let mut before = Before::new();
    before.native.remote = Remote::unblocked();
    let lines: Vec<&str> = lines.lines().collect();
    let mut rest = lines.as_slice();
    before.reads(&mut rest, Some("oso-1"));
    before.sends("Reply with the single word: ready");
    let (native, now) = (&mut before.native, before.now);
    let control = native.control.as_mut().expect("its control layer");
    let id = (native.remote.begin(control, 7, now)).expect("asked").id();
    // The id oso asks with is random; the recording's is not.
    let (answer, rest) = rest.split_first().expect("its answer");
    let answer = answer.replace("\"oso-1\"", &format!("\"oso-{id}\""));
    before.line(&answer);
    let mut rest = rest;
    before.reads(&mut rest, None);
    insta::assert_snapshot!(before.whole());
}

#[test]
fn recorded_side_questions() {
    let lines = include_str!("../../../../sessions/native/fixtures/2.1.337/side_question.jsonl");
    let lines: Vec<&str> = lines.lines().collect();
    let mut lines = lines.as_slice();
    let mut before = Before::new();
    before.line(&initialized("{}"));
    for n in 1..=6 {
        let started = format!(r#""request_id":"oso-{n}","status":"started""#);
        before.reads(&mut lines, Some(&started));
        let (native, now) = (&mut before.native, before.now);
        let control = native.control.as_mut();
        let asked = (native.side).ask(control, &format!("Question {n}?"), now);
        assert!(asked.is_ok(), "question {n} went");
    }
    before.reads(&mut lines, None);
    insta::assert_snapshot!(before.whole());
}

/// The second reader: a session's earlier turns, from its transcript.
#[test]
fn recorded_transcript() {
    let lines = include_str!("../../../../sessions/native/fixtures/2.1.330/transcript.jsonl");
    let mut before = Before::new();
    let (turns, times, first) = reader::past(lines);
    before.native.rows.set_clock(Some(CLOCK));
    let changes = before.native.rows.past_at(turns, &times, first);
    before.changed(changes);
    before.note_state();
    insta::assert_snapshot!(before.whole());
}

#[test]
fn made_text() {
    let lines = include_str!("../../../../sessions/native/fixtures/made/text.jsonl");
    insta::assert_snapshot!(whole(
        &["Show me the colours", "Again, by a subagent"],
        lines
    ));
}

/// Text past `MAX_TEXT`, streamed, whole and both.
#[test]
fn made_cut() {
    let lines = include_str!("../../../../sessions/native/fixtures/made/cut.jsonl");
    // Two of them are more than is kept, and one is not.
    let long = "é".repeat(MAX_TEXT / 4 + 1_000);
    let lines = lines.replace("LONG", &long);
    insta::assert_snapshot!(whole(&["Say a lot"], &lines));
}

#[test]
fn made_tools() {
    let lines = include_str!("../../../../sessions/native/fixtures/made/tools.jsonl");
    insta::assert_snapshot!(whole(&["Use every tool"], lines));
}

/// Which searches share a row, each tool's name alone and with its input, and the to-do calls.
#[test]
fn made_calls() {
    let lines = include_str!("../../../../sessions/native/fixtures/made/calls.jsonl");
    insta::assert_snapshot!(whole(&["Search", "Name them", "List them"], lines));
}

#[test]
fn made_requests() {
    let lines = include_str!("../../../../sessions/native/fixtures/made/requests.jsonl");
    insta::assert_snapshot!(whole(&["Ask me first"], lines));
}

/// A request about every tool whose name is read, those that are not their call's, and those marked
/// as the person's.
#[test]
fn made_asks() {
    let lines = include_str!("../../../../sessions/native/fixtures/made/asks.jsonl");
    insta::assert_snapshot!(whole(&["Ask me about every tool"], lines));
}

#[test]
fn made_turns() {
    let lines = include_str!("../../../../sessions/native/fixtures/made/turns.jsonl");
    let lines: Vec<&str> = lines.lines().collect();
    let mut lines = lines.as_slice();
    let mut before = Before::new();
    for text in ["First", "Stop me", "Fail"] {
        before.sends(text);
    }
    for command in ["model", "effort"] {
        let ends = format!(r#""local_command":"{command}""#);
        before.reads(&mut lines, Some(&ends));
        before.sends(&format!(
            "/{command} {}",
            if command == "model" { "opus" } else { "high" }
        ));
    }
    before.reads(&mut lines, None);
    insta::assert_snapshot!(before.whole());
}

#[test]
fn made_rest() {
    let lines = include_str!("../../../../sessions/native/fixtures/made/rest.jsonl");
    let mut before = Before::new();
    let change = (before.native.rows).sent_brief("Do the work\nin two lines", "session helper");
    before.changed(change);
    before.sends("A picture");
    before.note_state();
    let lines: Vec<&str> = lines.lines().collect();
    before.reads(&mut lines.as_slice(), None);
    insta::assert_snapshot!(before.whole());
}

/// Whose model and tokens count, what a turn alone cost, how it ended, the status, and tasks that
/// failed, stopped or are of no call known.
#[test]
fn made_ends() {
    let lines = include_str!("../../../../sessions/native/fixtures/made/ends.jsonl");
    let lines: Vec<&str> = lines.lines().collect();
    let mut lines = lines.as_slice();
    let mut before = Before::new();
    for text in ["Who answers", "Another model", "Costs", "Ends"] {
        before.reads(&mut lines, Some(text));
        before.sends(text);
    }
    // Each is asked just before the end that answers it, or names another command.
    for (command, reply) in [
        ("/model sonnet", "Set model to sonnet"),
        ("/effort low", "Set effort level to low"),
        ("/effort max", "Set effort level to max"),
        ("/effort high", "Set effort level to high"),
    ] {
        before.reads(&mut lines, Some(reply));
        before.sends(command);
    }
    for text in ["After the commands", "Three tasks"] {
        before.reads(&mut lines, Some(text));
        before.sends(text);
    }
    before.reads(&mut lines, None);
    insta::assert_snapshot!(before.whole());
}

/// What is sent before the lines of `origins.jsonl` that say the same.
const SENT: [&str; 7] = [
    "Sent, and nothing said of it",
    "Sent, and its origin is null",
    "Sent, and a person elsewhere says the same",
    "Sent, and a task says the same",
    "Sent, and one from the queue says the same",
    "Sent, and the queue is done with its id",
    "Sent, and another session says the same",
];

/// Whose each message is by its line's origin, with Remote Control off.
#[test]
fn made_origins() {
    let lines = include_str!("../../../../sessions/native/fixtures/made/origins.jsonl");
    insta::assert_snapshot!(whole(&SENT, lines));
}

/// The same lines where messages may come from claude.ai.
#[test]
fn made_origins_watched() {
    let lines = include_str!("../../../../sessions/native/fixtures/made/origins.jsonl");
    let mut before = Before::new();
    before.native.remote = Remote::unblocked();
    insta::assert_snapshot!(whole_of(before, &SENT, lines));
}
