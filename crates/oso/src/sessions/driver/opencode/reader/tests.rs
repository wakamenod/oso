//! Tests of the common events that opencode's lines give (ADR 0341): over the recorded lines,
//! and over a few made ones. `asks` has what waits for the person, and how a refusal ends a turn;
//! `exits` what a command's exit status says; `turns` the ends the plugin tells; `taken` when a message is taken; `steering` what became of one sent into a turn; `resuming` a conversation there is already;
//! `options` what it can be set to; `order` whatever lines come in whatever order.
//!
//! Must not depend on: `app`, threads or a process; these tests drive the pure part only.

mod again;
mod asks;
mod exits;
mod forms;
mod loading;
mod options;
mod order;
mod resuming;
mod steering;
mod taken;
mod turns;

use serde_json::json;

use super::*;
use crate::sessions::driver::acp::prompt;
use crate::sessions::driver::acp::tests::RECORDED;
use crate::sessions::driver::event::call::{Kind as CallKind, ToolResult};
use crate::sessions::driver::event::images::Source;
use crate::sessions::driver::event::turn::Fault;
use crate::sessions::driver::event::{Block, BlockKind, MAX_TEXT, Part, Partial};
use crate::sessions::driver::opencode::plugin::lines as plugin;

const ROOT: &str = "ses_0000000000abcdefABCDEF0001";
const CHILD: &str = "ses_0000000000abcdefABCDEF0002";

fn reader() -> Reader {
    Reader::new("/work".to_owned(), Some(ROOT.to_owned()))
}

fn give(reader: &mut Reader, line: &Value) -> Gave {
    reader.read(line.to_string().as_bytes())
}

fn events(gave: &Gave) -> Vec<Event> {
    let event = |told: &Told| match told {
        Told::Event(event) => Some(event.clone()),
        Told::Own(_) => None,
    };
    gave.told.iter().filter_map(event).collect()
}

/// What no event of `gave` says: at most one, after them, but for where the start is.
fn rest(gave: &Gave) -> Option<&Own> {
    let own = |told: &Told| matches!(told, Told::Own(_));
    let start = |told: &&Told| matches!(told, Told::Own(Own::Start(_)));
    let starts = gave.told.iter().filter(start).count();
    let first = gave.told.iter().position(own)?;
    assert_eq!(first + 1 + starts, gave.told.len());
    match &gave.told[first] {
        Told::Own(own) => Some(own),
        Told::Event(_) => None,
    }
}

/// The line of `update` of the session itself.
fn own(update: &Value) -> Value {
    json!({ "method": "session/update", "params": { "sessionId": ROOT, "update": update } })
}

/// The line of a subagent's `update`.
fn childs(update: &Value) -> Value {
    json!({ "method": "opencode/session/child_update", "params": {
        "rootSessionId": ROOT, "childSessionId": CHILD, "parentSessionId": ROOT,
        "type": "update", "update": update,
    }})
}

fn chunk(kind: &str, message: Option<&str>, text: &str) -> Value {
    let mut chunk = json!({
        "sessionUpdate": format!("{kind}_chunk"),
        "content": { "type": "text", "text": text },
    });
    if let Some(message) = message {
        chunk["messageId"] = json!(message);
    }
    chunk
}

fn call(id: &str, status: &str, more: &Value) -> Value {
    let mut call =
        json!({ "sessionUpdate": "tool_call_update", "toolCallId": id, "status": status });
    for (key, value) in more.as_object().expect("fields") {
        call[key] = value.clone();
    }
    call
}

/// `events` in short, a word or two each.
fn short(events: &[Event]) -> Vec<String> {
    let under = |parent: &Option<String>| if parent.is_some() { "sub " } else { "" };
    let one = |event: &Event| match event {
        Event::Partial(Partial { parent, part, .. }) => {
            let under = under(parent);
            match part {
                Part::Start { block, .. } => match block {
                    BlockKind::Text => format!("{under}text"),
                    BlockKind::Thinking => format!("{under}thought"),
                    BlockKind::ToolUse(call) => format!("{under}call {}", call.id),
                    BlockKind::Other => "?".to_owned(),
                },
                Part::Delta { text, .. } => format!("{under}+{text}"),
                Part::Stop { .. } => format!("{under}stop"),
                Part::Message | Part::Other => "?".to_owned(),
            }
        }
        Event::Message(message) => match &message.blocks[..] {
            [Block::Text(text) | Block::Thinking { text, .. }] => {
                format!("{}={text}", under(&message.parent))
            }
            [Block::ToolUse { input, .. }] => {
                format!(
                    "{}does {}",
                    under(&message.parent),
                    input.text.as_deref().unwrap_or("-")
                )
            }
            _ => "?".to_owned(),
        },
        Event::User { message, .. } => match (&message.text, &message.results[..]) {
            (Some(text), []) => format!("{}person {text}", under(&message.parent)),
            (None, [result]) => {
                let how = if result.error { "failed" } else { "gave" };
                format!("{}{how} {}", under(&message.parent), result.text)
            }
            _ => "?".to_owned(),
        },
        Event::Ready { ready, .. } => format!("ready {} {}", ready.model, ready.version),
        Event::Status { status, .. } => format!("{status:?}"),
        Event::Compacted(_) => "compacted".to_owned(),
        Event::TurnEnded { turn, .. } => format!("ended {:?}", turn.how),
        Event::Background { tasks } => format!("{tasks} run"),
        Event::Options(_) => "options".to_owned(),
        Event::Commands(commands) => format!("{} commands", commands.len()),
        Event::Request(request) => format!("asks {}", request.id()),
        Event::Cancel(id) => format!("asks no more {}", id.as_deref().unwrap_or_default()),
        _ => "?".to_owned(),
    };
    events.iter().map(one).collect()
}

fn told(reader: &mut Reader, lines: &[Value]) -> Vec<String> {
    let events: Vec<Event> = (lines.iter())
        .flat_map(|line| events(&give(reader, line)))
        .collect();
    short(&events)
}

fn result_of(gave: &Gave) -> ToolResult {
    let results = events(gave).into_iter().find_map(|event| match event {
        Event::User { message, .. } => message.results.into_iter().next(),
        _ => None,
    });
    results.expect("a result")
}

#[test]
fn a_recorded_session_gives_its_events_in_order() {
    let mut reader = Reader::new("/work".to_owned(), None);
    reader.send(Sent::Initialize, |_| String::new());
    reader.word(true);
    // The reader asks for the session itself; the person's message goes once it is open.
    let gave: Vec<Gave> = (RECORDED.lines().enumerate())
        .map(|(at, line)| {
            let gave = reader.read(line.as_bytes());
            assert_eq!(gave.reply.is_empty(), at != 0, "line {at}");
            // Once: the recording has one turn.
            assert!(at != 1 || reader.message("write it").is_some());
            gave
        })
        .collect();
    let events: Vec<Event> = gave.iter().flat_map(events).collect();
    let expected = [
        "ready stand/m 2.6.7",
        "options",
        "2 commands",
        // The one here has the line of a load too, which is no live turn's.
        "person write it",
        "person write it",
        "text",
        "+Writing ⟨it⟩.\n",
        "stop",
        "=Writing ⟨it⟩.\n",
        "call call_1",
        "does echo hi > made.txt",
        "asks 2",
        "gave (no output)",
        "call call_2",
        "does subagent",
        "failed No such agent",
        "1 run",
        "sub call ses_0000000000abcdefABCDEF0002:call_3",
        "sub does ls",
        "asks 3",
        "ended Done",
    ];
    assert_eq!(short(&events), expected);
    let Event::Ready { ready, .. } = &events[0] else {
        panic!("not ready");
    };
    assert_eq!(
        (ready.conversation.as_str(), ready.directory.as_str()),
        (ROOT, "/work")
    );
    let form = |gave: &&Gave| matches!(rest(gave), Some(Own::Form(_)));
    assert_eq!(gave.iter().filter(form).count(), 1);
}

#[test]
fn a_block_ends_when_something_else_comes() {
    let mut reader = reader();
    let lines = [
        own(&chunk("agent_thought", Some("a"), "h")),
        own(&chunk("agent_thought", Some("a"), "m")),
        // Another kind, then another message, then one that names none.
        own(&chunk("agent_message", Some("a"), "x")),
        own(&chunk("agent_message", Some("b"), "y")),
        own(&chunk("agent_message", None, "z")),
        own(&call("c", "pending", &json!({ "name": "shell" }))),
        own(&chunk("agent_message", Some("b"), "w")),
        own(
            &json!({ "sessionUpdate": "compaction_update", "compactionId": "k", "status": "in_progress" }),
        ),
    ];
    let expected = [
        "thought",
        "+h",
        "+m",
        "stop",
        "=hm",
        "text",
        "+x",
        "stop",
        "=x",
        "text",
        "+y",
        "+z",
        "stop",
        "=yz",
        "call c",
        "text",
        "+w",
        "stop",
        "=w",
        "Compacting",
    ];
    assert_eq!(told(&mut reader, &lines), expected);
}

#[test]
fn a_subagents_text_does_not_mix_with_the_sessions() {
    let mut reader = reader();
    let status = json!({ "method": "opencode/session/child_update", "params": {
        "rootSessionId": ROOT, "childSessionId": CHILD, "parentSessionId": ROOT,
        "type": "status", "status": "completed",
    }});
    let lines = [
        own(&chunk("agent_message", Some("a"), "x")),
        childs(&chunk("agent_message", Some("a"), "1")),
        own(&chunk("agent_message", Some("a"), "y")),
        childs(&chunk("agent_message", Some("a"), "2")),
        status,
    ];
    let expected = [
        "text", "+x", "sub text", "sub +1", "+y", "sub +2", "sub stop", "sub =12",
    ];
    assert_eq!(told(&mut reader, &lines), expected);
    // One of another session's is no event.
    let mut other = lines[1].clone();
    other["params"]["rootSessionId"] = json!("ses_other");
    let gave = give(&mut reader, &other);
    assert!(events(&gave).is_empty() && rest(&gave).is_some());
}

#[test]
fn the_subagents_that_run_are_counted() {
    let mut reader = reader();
    let mut at = |child: &str, status: &str| {
        let line = json!({ "method": "opencode/session/child_update", "params": {
            "rootSessionId": ROOT, "childSessionId": child, "parentSessionId": ROOT,
            "type": "status", "status": status,
        }});
        let gave = give(&mut reader, &line);
        assert!(rest(&gave).is_some(), "its error is no event's");
        short(&events(&gave)).join(",")
    };
    assert_eq!(at("a", "created"), "");
    assert_eq!(at("a", "running"), "1 run");
    assert_eq!(at("a", "running"), "");
    assert_eq!(at("b", "running"), "2 run");
    assert_eq!(at("a", "failed"), "1 run");
    assert_eq!(at("a", "completed"), "");
    assert_eq!(at("b", "later"), "");
    assert_eq!(at("b", "interrupted"), "0 run");
    // One that goes on counts again, and so many at most.
    for n in 0..MAX_CHILDREN {
        assert_eq!(at(&n.to_string(), "running"), format!("{} run", n + 1));
    }
    assert_eq!(at("a", "running"), "");
}

#[test]
fn a_call_that_does_not_say_whose_it_is_is_not_the_sessions() {
    let mut reader = reader();
    let meta = json!({ "name": "shell", "_meta": { "opencode/child-session": 1 } });
    let gave = give(&mut reader, &own(&call("c", "in_progress", &meta)));
    assert!(events(&gave).is_empty() && rest(&gave).is_some());
}

#[test]
fn a_call_is_given_its_input_once_it_runs_and_nothing_twice() {
    let mut reader = reader();
    let input = |command: &str| json!({ "rawInput": { "command": command } });
    let start = json!({ "name": "shell", "title": "shell", "rawInput": { "cwd": "/work" } });
    let lines = [
        own(&call("c", "pending", &start)),
        own(&call("c", "pending", &input("l"))),
        own(&call("c", "in_progress", &input("ls"))),
        own(&call("c", "in_progress", &input("rm"))),
        own(&call("c", "completed", &json!({}))),
        own(&call("c", "completed", &json!({}))),
        own(&call("c", "in_progress", &json!({}))),
    ];
    assert_eq!(told(&mut reader, &lines), ["call c", "does ls", "gave "]);
}

#[test]
fn a_result_has_its_text_its_changes_and_its_pictures() {
    let mut reader = reader();
    let text =
        |text: &str| json!({ "type": "content", "content": { "type": "text", "text": text } });
    let picture = |mime: &str, data: &str| json!({ "type": "content", "content": { "type": "image", "mimeType": mime, "data": data } });
    let old = "1\n2\n3\n4\n5\n6\n7\n8\n9\n";
    let gave = json!({ "content": [
        text("one"),
        { "type": "diff", "path": "/work/a", "oldText": old, "newText": old.replace("6\n", "six\nsix\n") },
        { "type": "diff", "path": "/work/b", "oldText": null, "newText": "n" },
        text("two"),
        picture("image/png", "AAAA"),
        picture("image/tiff", "AAAA"),
        picture("image/png", "*"),
    ]});
    let gave = give(&mut reader, &own(&call("c", "completed", &gave)));
    let result = result_of(&gave);
    assert_eq!(
        (result.text.as_str(), result.lines, result.cut),
        ("one\ntwo", 2, false)
    );
    assert_eq!(result.changed, (3, 1));
    let [change, new] = &result.patch[..] else {
        panic!("{:?}", result.patch);
    };
    assert_eq!(
        (
            change.old_start,
            change.old_lines,
            change.new_start,
            change.new_lines
        ),
        (3, 7, 3, 8)
    );
    assert_eq!(
        change.lines,
        [" 3", " 4", " 5", "-6", "+six", "+six", " 7", " 8", " 9"]
    );
    assert_eq!(
        (new.old_start, new.old_lines, new.new_start, new.new_lines),
        (0, 0, 1, 1)
    );
    assert_eq!(new.lines, ["+n"]);
    let [kept, tiff, bad] = &result.images.read[..] else {
        panic!("{:?}", result.images);
    };
    assert_eq!(kept.name.as_deref(), Some("c-0.png"));
    assert_eq!(kept.bytes.as_deref(), Some(&[0, 0, 0][..]));
    assert!(
        [tiff, bad]
            .iter()
            .all(|image| image.source == Source::Unreadable)
    );
}

#[test]
fn a_change_whose_text_was_cut_makes_no_hunks() {
    let mut reader = reader();
    let long = "a\n".repeat(MAX_TEXT / 2 + 1);
    let gave = json!({ "content": [
        { "type": "diff", "path": "/work/a", "oldText": long, "newText": "a\n" },
    ]});
    let gave = give(&mut reader, &own(&call("c", "completed", &gave)));
    assert!(result_of(&gave).patch.is_empty());
}

#[test]
fn a_calls_kind_is_its_names_or_else_the_agents_hint() {
    let mut reader = reader();
    let mut kind = |name: &str, hint: &str| {
        let id = format!("{name}{hint}");
        let line = own(&call(
            &id,
            "pending",
            &json!({ "name": name, "kind": hint }),
        ));
        let gave = give(&mut reader, &line);
        let [
            Event::Partial(Partial {
                part:
                    Part::Start {
                        block: BlockKind::ToolUse(call),
                        ..
                    },
                ..
            }),
        ] = &events(&gave)[..]
        else {
            panic!("{gave:?}");
        };
        (
            call.kind,
            call.server.as_ref().map(|server| server.tool.clone()),
        )
    };
    assert_eq!(kind("shell", "read"), (CallKind::Run, None));
    assert_eq!(kind("subagent", "think"), (CallKind::Agent, None));
    assert_eq!(
        kind("oso_ping", "read"),
        (CallKind::Channel, Some("ping".to_owned()))
    );
    assert_eq!(kind("else", "read"), (CallKind::Read, None));
    assert_eq!(kind("else", "later"), (CallKind::Other, None));
}

#[test]
fn a_turn_says_how_it_ended_and_what_the_session_cost() {
    let mut reader = reader();
    let options = json!({ "sessionUpdate": "config_option_update", "configOptions": [{
        "id": "model", "category": "model", "type": "select", "currentValue": "p/m", "options": [],
    }]});
    give(&mut reader, &own(&options));
    let usage = json!({ "sessionUpdate": "usage_update", "used": 5, "size": 100,
        "cost": { "amount": 0.5, "currency": "USD" } });
    assert!(rest(&give(&mut reader, &own(&usage))).is_some());
    let mut end = |answer: Value| {
        let sent = reader.send(Sent::Prompt, |id| prompt::prompt(id, ROOT, "hi"));
        let mut line = answer;
        line["id"] = json!(sent.expect("no other prompt waits").0);
        give(&mut reader, &line)
    };
    let failed = |kind: Fault, why: Option<&str>| How::Failed {
        kind,
        why: why.map(str::to_owned),
    };
    for (answer, how) in [
        (json!({ "result": { "stopReason": "end_turn" } }), How::Done),
        (
            json!({ "result": { "stopReason": "refusal" } }),
            failed(Fault::Refused, None),
        ),
        (
            json!({ "result": { "stopReason": "max_tokens" } }),
            failed(Fault::TokenLimit, None),
        ),
        (
            json!({ "result": { "stopReason": "max_turn_requests" } }),
            failed(Fault::TurnLimit, None),
        ),
        (
            json!({ "result": { "stopReason": "later" } }),
            failed(Fault::Other("later".to_owned()), None),
        ),
        (
            json!({ "error": { "code": -32000, "message": "sign in" } }),
            failed(Fault::Other("-32000".to_owned()), Some("sign in")),
        ),
    ] {
        let gave = end(answer);
        let [Event::TurnEnded { turn, local: None }] = &events(&gave)[..] else {
            panic!("{gave:?}");
        };
        assert_eq!(turn.how, how);
        assert_eq!(
            (turn.cost_usd, turn.conversation.as_str()),
            (Some(0.5), ROOT)
        );
        assert_eq!(turn.windows, [("p/m".to_owned(), 100)]);
        // An error may mean that the message was never taken, which who sent it must know.
        assert!(matches!(rest(&gave), Some(Own::Said(_))));
    }
}

#[test]
fn a_compaction_ends_once() {
    let mut reader = reader();
    let at = |id: &str, status: &str| {
        own(&json!({ "sessionUpdate": "compaction_update", "compactionId": id, "status": status }))
    };
    let lines = [
        at("a", "in_progress"),
        at("a", "completed"),
        at("a", "completed"),
        at("b", "in_progress"),
        at("b", "failed"),
        at("c", "cancelled"),
    ];
    let (ok, bad) = ("Compacted { ok: true }", "Compacted { ok: false }");
    let expected = ["Compacting", ok, "compacted", "Compacting", bad, ok];
    assert_eq!(told(&mut reader, &lines), expected);
}

#[test]
fn a_session_whose_id_is_not_opencodes_is_not_ready() {
    let mut reader = Reader::new("/work".to_owned(), None);
    reader.send(Sent::Open, |_| String::new());
    let gave = give(
        &mut reader,
        &json!({ "id": 1, "result": { "sessionId": "--help" } }),
    );
    assert!(events(&gave).is_empty() && rest(&gave).is_some());
}

#[test]
fn what_is_held_is_bounded() {
    let mut reader = reader();
    let part = "é".repeat(MAX_TEXT / 2);
    for _ in 0..3 {
        give(&mut reader, &own(&chunk("agent_message", Some("a"), &part)));
    }
    let gave = give(&mut reader, &own(&chunk("agent_message", Some("b"), "x")));
    let whole = events(&gave).iter().find_map(|event| match event {
        Event::Message(message) => Some(message.blocks[0].clone()),
        _ => None,
    });
    assert_eq!(whole, Some(Block::Text(part)));

    let one = |n: usize| {
        let mut line = childs(&chunk("agent_message", None, "x"));
        line["params"]["childSessionId"] = json!(format!("ses_{n}"));
        line
    };
    for n in 0..lanes::MAX_LANES * 2 {
        give(&mut reader, &one(n));
        give(
            &mut reader,
            &own(&call(&format!("c{n}"), "pending", &json!({}))),
        );
    }
    for n in 0..calls::MAX_CALLS * 2 {
        give(
            &mut reader,
            &own(&call(&format!("d{n}"), "pending", &json!({}))),
        );
    }
    assert_eq!(reader.lanes.len(), lanes::MAX_LANES);
    assert_eq!(reader.calls.len(), calls::MAX_CALLS);
}
