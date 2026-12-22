//! oso's words for what a session does, from the events of its stream, and how long each stays.
//!
//! Must not depend on: threads, the UI or the clock; each test gives the instants.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::{CELLS, HOLD, Said, Word, does};
use crate::sessions::driver::claude::wire::parse;
use crate::sessions::native::rows::Rows;

/// A session's rows and the word said of it.
struct Session {
    rows: Rows,
    word: Word,
}

impl Session {
    fn new() -> Self {
        Self {
            rows: Rows::new(PathBuf::from("/w")),
            word: Word::default(),
        }
    }

    fn line(&mut self, line: &Value) {
        let event = parse(line.to_string().as_bytes());
        self.word.event(&event);
        let _ = self.rows.apply(event);
    }

    /// What it would say with nothing held.
    fn says(&self) -> String {
        does(self.rows.under_way(), false).to_string()
    }

    fn settle(&mut self, now: Instant) -> bool {
        self.word.settle(now, &self.rows, false)
    }

    fn said(&self) -> String {
        self.word.said().to_string()
    }
}

fn call(id: &str, name: &str) -> Value {
    json!({"type": "assistant", "message": {"id": format!("m{id}"), "content": [
        {"type": "tool_use", "id": id, "name": name, "input": {}}
    ]}})
}

fn result(id: &str) -> Value {
    json!({"type": "user", "message": {"content": [
        {"type": "tool_result", "tool_use_id": id, "content": "ok"}
    ]}})
}

fn start(index: u64, block: &Value) -> Value {
    json!({"type": "stream_event", "api_message_id": "m", "event":
        {"type": "content_block_start", "index": index, "content_block": block}})
}

fn delta(index: u64) -> Value {
    let more = json!({"type": "text_delta", "text": "more"});
    json!({"type": "stream_event", "api_message_id": "m", "event":
        {"type": "content_block_delta", "index": index, "delta": more}})
}

/// `line` as a subagent's, of call `parent`.
fn under(parent: &str, mut line: Value) -> Value {
    line["parent_tool_use_id"] = json!(parent);
    line
}

fn end() -> Value {
    json!({"type": "result", "subtype": "success", "duration_ms": 10})
}

#[test]
fn each_tool_has_a_word_of_osos_own() {
    let long = "x".repeat(300);
    let cases = [
        ("Bash", "Bash"),
        ("Read", "Read"),
        ("Edit", "Edit"),
        ("MultiEdit", "Edit"),
        ("NotebookEdit", "Edit"),
        ("Write", "Write"),
        ("Grep", "Grep"),
        ("Glob", "Glob"),
        ("WebFetch", "Web"),
        ("WebSearch", "Web"),
        ("Agent", "Agent"),
        ("Task", "Agent"),
        ("Skill", "Skill"),
        ("TodoWrite", "tool"),
        ("mcp__server__Read", "tool"),
        ("bash", "tool"),
        ("Bash\n\u{202e}", "tool"),
        ("", "tool"),
        (&long, "tool"),
    ];
    for (name, word) in cases {
        let mut session = Session::new();
        session.line(&call("t", name));
        assert_eq!(session.says(), word, "{name:?}");
    }
}

#[test]
fn several_calls_are_counted_under_their_word_or_as_tools() {
    let mut session = Session::new();
    for id in ["a", "b", "c"] {
        session.line(&call(id, "Read"));
    }
    assert_eq!(session.says(), "Read ×3");
    session.line(&call("d", "Bash"));
    assert_eq!(session.says(), "4 tools");
    session.line(&result("d"));
    session.line(&result("a"));
    assert_eq!(session.says(), "Read ×2");
    session.line(&result("b"));
    session.line(&result("c"));
    assert_eq!(session.says(), "");
    // Two tools of one word are counted under it.
    session.line(&call("e", "Edit"));
    session.line(&call("f", "NotebookEdit"));
    assert_eq!(session.says(), "Edit ×2");
}

#[test]
fn no_count_is_wider_than_its_place() {
    for said in [
        Said::Word("Agent", 99),
        Said::Word("Agent", 100),
        Said::Word("compacting", 1),
        Said::Word("thinking", 1),
        Said::Tools(99),
        Said::Tools(usize::MAX),
    ] {
        assert!(said.to_string().chars().count() <= CELLS, "{said}");
    }
    let mut session = Session::new();
    for n in 0..120 {
        session.line(&call(&format!("t{n}"), "Agent"));
    }
    assert_eq!(session.says(), "Agent ×99+");
}

#[test]
fn a_block_is_said_while_it_streams_and_a_call_from_its_first_byte() {
    let mut session = Session::new();
    session.line(&start(0, &json!({"type": "thinking", "thinking": ""})));
    assert_eq!(session.says(), "thinking");
    session.line(
        &json!({"type": "assistant", "message": {"id": "m", "content": [
            {"type": "thinking", "thinking": "so"}
        ]}}),
    );
    assert_eq!(session.says(), "");
    session.line(&start(1, &json!({"type": "text", "text": ""})));
    assert_eq!(session.says(), "writing");
    let edit = json!({"type": "tool_use", "id": "t", "name": "Edit", "input": {}});
    session.line(&start(2, &edit));
    assert_eq!(session.says(), "Edit", "a tool goes first");
    session.line(&json!({"type": "assistant", "message": {"id": "m", "content": [edit]}}));
    assert_eq!(session.says(), "Edit", "one call, whole");
    session.line(
        &json!({"type": "assistant", "message": {"id": "m", "content": [
            {"type": "text", "text": "done"}
        ]}}),
    );
    session.line(&result("t"));
    assert_eq!(session.says(), "");
}

#[test]
fn a_subagent_is_its_call_alone() {
    let mut session = Session::new();
    session.line(&call("t", "Agent"));
    session.line(&under("t", call("s1", "Bash")));
    session.line(&under("t", start(0, &json!({"type": "text", "text": ""}))));
    assert_eq!(session.says(), "Agent");
    session.line(&under("t", result("s1")));
    assert_eq!(session.says(), "Agent");
    session.line(&result("t"));
    assert_eq!(session.says(), "");
}

#[test]
fn a_compaction_is_said_while_no_tool_runs() {
    let mut session = Session::new();
    let compacting = |session: &Session| does(session.rows.under_way(), true).to_string();
    assert_eq!(compacting(&session), "compacting");
    session.line(&start(0, &json!({"type": "text", "text": ""})));
    assert_eq!(compacting(&session), "compacting");
    session.line(&call("t", "Bash"));
    assert_eq!(compacting(&session), "Bash");
}

/// A call refused, and one with no result at the turn's end, leave no word.
#[test]
fn a_refusal_ends_its_call_and_the_turns_end_all_at_once() {
    let now = Instant::now();
    let mut session = Session::new();
    session.line(&call("t", "Bash"));
    session.line(&json!({"type": "system", "subtype": "permission_denied",
        "tool_name": "Bash", "tool_use_id": "t", "message": "no"}));
    assert_eq!(session.says(), "");
    session.line(&call("u", "Bash"));
    assert!(session.settle(now));
    assert_eq!(session.said(), "Bash");
    session.line(&end());
    assert_eq!(session.word.said(), Said::Nothing, "not held past the turn");
    assert_eq!((session.says().as_str(), session.word.due()), ("", None));
    assert!(!session.settle(now + HOLD), "nor said again");
}

#[test]
fn a_word_stays_a_second_and_then_the_newest_is_said() {
    let t = Instant::now();
    let at = |ms| t + Duration::from_millis(ms);
    let mut session = Session::new();
    assert!(!session.settle(t), "nothing to say");
    session.line(&call("a", "Read"));
    assert!(session.settle(at(0)), "after nothing, at once");
    assert_eq!(session.word.due(), None, "no event since");
    // Ten quick calls within the second: the word does not change.
    session.line(&result("a"));
    for n in 1..=10 {
        session.line(&call(&format!("b{n}"), "Grep"));
        assert!(!session.settle(at(n * 90)));
        assert_eq!(session.said(), "Read");
        assert_eq!(session.word.due(), Some(t + HOLD));
        session.line(&result(&format!("b{n}")));
    }
    session.line(&call("c", "Bash"));
    assert!(!session.settle(at(999)));
    assert!(session.settle(at(1000)));
    assert_eq!(session.said(), "Bash");
    // Nothing takes a word's place after its second too, and a word nothing's at once.
    session.line(&result("c"));
    assert!(!session.settle(at(1500)));
    assert!(session.settle(at(2000)));
    assert_eq!(
        (session.word.said(), session.word.due()),
        (Said::Nothing, None)
    );
    session.line(&call("d", "Edit"));
    assert!(session.settle(at(2001)));
}

/// A reply streams in thousands of parts: they ask for no look at the turn's rows, however many
/// it has.
#[test]
fn the_parts_of_a_block_that_streams_ask_for_nothing() {
    let t = Instant::now();
    let mut session = Session::new();
    session.line(&start(0, &json!({"type": "text", "text": ""})));
    assert!(session.settle(t));
    assert_eq!(session.said(), "writing");
    for _ in 0..3 {
        session.line(&delta(0));
        assert_eq!(session.word.due(), None);
        assert!(!session.word.unread);
    }
    // The same word again is no change, and waits for nothing more.
    session.line(&json!({"type": "system", "subtype": "status", "status": "requesting"}));
    assert_eq!(session.word.due(), Some(t + HOLD));
    assert!(!session.settle(t + HOLD));
    assert_eq!(session.word.due(), None);
}
