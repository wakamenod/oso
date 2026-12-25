//! Tests of what is over before its turn ends: which rows still say that something runs.
//!
//! Must not depend on: threads or the UI; lines of the stream, folded in and rendered.

use std::path::Path;

use serde_json::{Value, json};

use super::super::Rows;
use crate::sessions::driver::claude::wire::parse;
use crate::sessions::native::render::{Face, render};

/// The rows after `lines`.
fn after(rows: &mut Rows, lines: &[Value]) {
    for line in lines {
        let changes = rows.apply(parse(line.to_string().as_bytes()));
        for pair in changes.windows(2) {
            assert!(pair[0].row() < pair[1].row(), "once each, in order: {line}");
        }
    }
}

fn rows(lines: &[Value]) -> Rows {
    let mut rows = Rows::new("/w".into());
    after(&mut rows, lines);
    rows
}

/// The rows that say that something runs, each with single spaces.
fn running(rows: &Rows) -> Vec<String> {
    (rows.rows().iter())
        .map(|row| render(row, Path::new("/w"), 100))
        .filter(|drawn| drawn.faces.iter().any(|(_, face)| *face == Face::Running))
        .map(|drawn| drawn.text.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect()
}

/// All that the rows show, each with single spaces.
fn shown(rows: &Rows) -> Vec<String> {
    (rows.rows().iter())
        .map(|row| render(row, Path::new("/w"), 100).text)
        .map(|text| text.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect()
}

fn starts(message: &str, parent: Option<&str>) -> Value {
    json!({"type": "stream_event", "parent_tool_use_id": parent, "api_message_id": message,
        "event": {"type": "message_start", "message": {"id": message}}})
}

fn block(message: &str, parent: Option<&str>, index: u64, block: Value) -> Value {
    json!({"type": "stream_event", "parent_tool_use_id": parent, "api_message_id": message,
        "event": {"type": "content_block_start", "index": index, "content_block": block}})
}

fn call(id: &str, name: &str, parent: Option<&str>) -> Value {
    let input = json!({"command": id, "description": "look"});
    json!({"type": "assistant", "parent_tool_use_id": parent, "message": {"id": format!("m-{id}"),
        "content": [{"type": "tool_use", "id": id, "name": name, "input": input}]}})
}

fn result(id: &str) -> Value {
    json!({"type": "user", "message": {"content": [
        {"type": "tool_result", "tool_use_id": id, "content": "ok"}]}})
}

fn background(tasks: usize) -> Value {
    let tasks: Vec<Value> = (0..tasks)
        .map(|at| json!({"task_id": at.to_string()}))
        .collect();
    json!({"type": "system", "subtype": "background_tasks_changed", "tasks": tasks})
}

fn task_ends(call: &str, status: &str) -> Value {
    json!({"type": "system", "subtype": "task_notification", "tool_use_id": call, "status": status})
}

const THINKING: &str = "thinking";

/// A message that broke off is over as the next starts: its thought, its reply and its half-written
/// call. Another agent's message is not.
#[test]
fn a_message_that_broke_off_is_over_as_the_same_agents_next_one_starts() {
    let thinks = || json!({"type": THINKING, "thinking": ""});
    let writes = json!({"type": "tool_use", "id": "t", "name": "Bash", "input": {}});
    let mut rows = rows(&[
        call("agent", "Agent", None),
        starts("sub", Some("agent")),
        block("sub", Some("agent"), 0, thinks()),
        starts("m1", None),
        block("m1", None, 0, thinks()),
        block("m1", None, 1, writes),
    ]);
    assert_eq!(running(&rows).len(), 4, "{:?}", shown(&rows));
    after(&mut rows, &[starts("m2", None)]);
    let left = running(&rows);
    assert_eq!(left.len(), 2, "the agent and what it thinks: {left:?}");
    assert!(left[1].starts_with('│'), "{left:?}");
    let all = shown(&rows);
    assert!(
        all.iter().any(|row| row.contains("Bash unfinished")),
        "{all:?}"
    );
    // The subagent's own next message ends what it left.
    after(&mut rows, &[starts("sub-2", Some("agent"))]);
    assert_eq!(running(&rows).len(), 1);
}

/// The blocks of one message do not end each other, nor does the end of a message's own stream.
#[test]
fn one_messages_blocks_stream_beside_each_other() {
    let write = |id: &str| json!({"type": "tool_use", "id": id, "name": "Bash", "input": {}});
    let mut whole = call("a", "Bash", None);
    whole["message"]["id"] = json!("m");
    let rows = rows(&[
        starts("m", None),
        block("m", None, 0, write("a")),
        block("m", None, 1, write("b")),
        whole,
    ]);
    assert_eq!(running(&rows).len(), 2);
}

/// As a subagent's call has its result, a call it left is over, and so is what an agent of its own
/// left; another agent's runs on.
#[test]
fn a_subagent_that_is_over_leaves_no_call_running() {
    let mut rows = rows(&[
        call("one", "Agent", None),
        call("two", "Agent", None),
        call("inner", "Agent", Some("one")),
        call("deep", "Bash", Some("inner")),
        call("left", "Bash", Some("one")),
        call("other", "Bash", Some("two")),
        block(
            "think",
            Some("one"),
            0,
            json!({"type": THINKING, "thinking": ""}),
        ),
    ]);
    after(&mut rows, &[result("one")]);
    let left = running(&rows);
    assert_eq!(left.len(), 2, "{left:?}");
    assert!(
        left[0].contains("Agent") && left[1].ends_with("other"),
        "{left:?}"
    );
    // A result that still comes says what became of the call.
    after(&mut rows, &[result("left")]);
    let all = shown(&rows);
    let row = all.iter().find(|row| row.ends_with("left")).unwrap();
    assert!(!row.contains("unfinished"), "{row}");
}

/// The call of an agent in the background has its result at once, and the agent's own calls come
/// after: they run until the stream says that it ended, however, or that nothing runs there.
#[test]
fn an_agent_in_the_background_runs_until_the_stream_says_that_it_ended() {
    let launched = |rows: &mut Rows| {
        after(
            rows,
            &[call("agent", "Agent", None), result("agent"), background(1)],
        );
        after(rows, &[json!({"type": "result", "subtype": "success"})]);
        after(rows, &[call("runs", "Bash", Some("agent"))]);
        assert_eq!(running(rows).len(), 1);
    };
    for ends in [
        task_ends("agent", "completed"),
        task_ends("agent", "failed"),
        task_ends("agent", "stopped"),
        background(0),
    ] {
        let mut rows = Rows::new("/w".into());
        launched(&mut rows);
        let goes_on = json!({"type": "system", "subtype": "task_progress", "tool_use_id": "agent",
            "description": "Look"});
        after(
            &mut rows,
            &[goes_on, task_ends("another", "failed"), background(1)],
        );
        assert_eq!(running(&rows).len(), 1);
        after(&mut rows, &[ends]);
        assert_eq!(running(&rows), Vec::<String>::new());
    }
}

/// An agent in the background outlives the agent that started it, and the session's own call and a
/// subagent whose call has no result run on while nothing runs in the background.
#[test]
fn what_runs_on_its_own_goes_on() {
    let mut rows = rows(&[
        call("outer", "Agent", None),
        call("inner", "Agent", Some("outer")),
        result("inner"),
        background(1),
        call("runs", "Bash", Some("inner")),
        result("outer"),
    ]);
    assert_eq!(running(&rows).len(), 1);
    after(&mut rows, &[background(0)]);
    assert_eq!(running(&rows).len(), 0);
    let agents = [
        call("agent", "Agent", None),
        call("its", "Bash", Some("agent")),
    ];
    after(&mut rows, &agents);
    after(&mut rows, &[call("own", "Bash", None), background(0)]);
    assert_eq!(running(&rows).len(), 3);
}
