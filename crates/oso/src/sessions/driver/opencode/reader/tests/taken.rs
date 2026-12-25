//! When the person's message is given as taken (ADR 0341): by the first that its own turn says, else by its
//! answer, once, and by nothing else.
//!
//! Must not depend on: `app`, threads or a process.

use serde_json::{Value, json};

use super::{CHILD, ROOT, call, childs, chunk, events, give, own, reader, short, told};
use crate::sessions::driver::acp::connection::Sent;
use crate::sessions::driver::acp::handshake;
use crate::sessions::driver::opencode::plugin::lines::How;
use crate::sessions::driver::opencode::reader::Reader;

/// A reader whose session is open and takes messages.
fn open() -> Reader {
    let mut reader = reader();
    let (id, _) =
        (reader.send(Sent::Initialize, |id| handshake::initialize(id, "1", None))).unwrap();
    let hello = json!({ "id": id, "result": {
        "protocolVersion": 1, "agentInfo": { "name": "OpenCode", "version": "2.6.7" } } });
    let line: Value = serde_json::from_str(&give(&mut reader, &hello).reply[0]).unwrap();
    reader.word(true);
    give(&mut reader, &json!({ "id": line["id"], "result": {} }));
    reader
}

/// Sends `text`: the number of its prompt.
fn send(reader: &mut Reader, text: &str) -> u64 {
    let line: Value = serde_json::from_str(&reader.message(text).unwrap()).unwrap();
    line["id"].as_u64().unwrap()
}

fn reply(id: &str, text: &str) -> Value {
    own(&chunk("agent_message", Some(id), text))
}

fn answer(id: u64, why: &str) -> Value {
    json!({ "id": id, "result": { "stopReason": why } })
}

fn error(id: u64) -> Value {
    json!({ "id": id, "error": { "code": -32603, "message": "broken" } })
}

fn asks(call: &Value) -> Value {
    json!({ "id": 7, "method": "session/request_permission", "params": {
        "sessionId": ROOT, "toolCall": call,
        "options": [{ "optionId": "o", "kind": "allow_once" }] } })
}

#[test]
fn a_message_is_taken_once_before_the_first_that_its_turn_says() {
    let shell = json!({ "rawInput": { "command": "ls" } });
    let asked = json!({ "toolCallId": "c", "name": "shell", "rawInput": { "command": "ls" } });
    for first in [
        reply("m1", "One"),
        own(&chunk("agent_thought", Some("m1"), "Hm")),
        own(&call("c", "in_progress", &shell)),
        asks(&asked),
    ] {
        let mut reader = open();
        let id = send(&mut reader, "hi");
        let said = told(&mut reader, &[first, reply("m2", "Two")]);
        assert_eq!(said[0], "person hi", "{said:?}");
        let end = told(&mut reader, &[answer(id, "end_turn")]);
        let taken = (said.iter().chain(&end)).filter(|said| *said == "person hi");
        assert_eq!(taken.count(), 1, "{said:?} {end:?}");
    }
}

#[test]
fn an_answer_takes_it_unless_it_is_an_error() {
    for why in ["end_turn", "cancelled", "max_tokens"] {
        let mut reader = open();
        let id = send(&mut reader, "hi");
        let said = told(&mut reader, &[answer(id, why)]);
        assert_eq!((&*said[0], said.len()), ("person hi", 2), "{why}");
    }
    let mut reader = open();
    let id = send(&mut reader, "hi");
    let said = told(&mut reader, &[error(id)]);
    assert!(
        said.len() == 1 && said[0].starts_with("ended Failed"),
        "{said:?}"
    );
    // What comes later is not of it, and the next message is told for itself.
    let id = send(&mut reader, "again");
    let said = told(&mut reader, &[reply("m1", "One"), error(id)]);
    assert_eq!(said[0], "person again");
    assert_eq!(
        said.iter().filter(|said| said.contains("person")).count(),
        1
    );
}

/// What says nothing of the turn, or cannot be told from the end of an earlier one.
#[test]
fn nothing_else_takes_it() {
    let mut reader = open();
    let id = send(&mut reader, "one");
    let shell = json!({ "rawInput": { "command": "ls" } });
    told(
        &mut reader,
        &[
            reply("m1", "One"),
            own(&call("c", "in_progress", &shell)),
            answer(id, "cancelled"),
        ],
    );
    let id = send(&mut reader, "two");
    let child = json!({ "id": CHILD, "parentID": ROOT });
    let of_a_child = json!({ "_meta": { "opencode/child-session": child } });
    let others = [
        reply("m1", " more"),
        own(&chunk("agent_message", None, "whose?")),
        own(&call("c", "completed", &json!({}))),
        own(&json!({ "sessionUpdate": "available_commands_update", "availableCommands": [] })),
        own(&json!({ "sessionUpdate": "current_mode_update", "currentModeId": "plan" })),
        own(&json!({ "sessionUpdate": "usage_update", "used": 1, "size": 2 })),
        own(&json!({ "sessionUpdate": "session_info_update", "title": "Files" })),
        childs(&chunk("agent_message", Some("m9"), "sub")),
        childs(&call("d", "in_progress", &shell)),
        own(&call("e", "in_progress", &of_a_child)),
    ];
    for line in others {
        let said = told(&mut reader, std::slice::from_ref(&line));
        assert!(
            !said.iter().any(|said| said.contains("person")),
            "{line} {said:?}"
        );
    }
    // What was left of the text before ends above it, whole.
    let said = told(&mut reader, &[reply("m1", " end"), reply("m2", "Two")]);
    let at = |what: &str| said.iter().position(|said| said == what).unwrap();
    let left = at("= morewhose? end");
    assert!(
        left < at("person two") && at("person two") < at("+Two"),
        "{said:?}"
    );
    told(&mut reader, &[answer(id, "end_turn")]);
}

#[test]
fn each_message_is_taken_by_its_own_turn() {
    let mut reader = open();
    for (text, message) in [("one", "m1"), ("two", "m2"), ("three", "m3")] {
        let id = send(&mut reader, text);
        assert_eq!(reader.message("too soon"), None);
        let said = told(
            &mut reader,
            &[reply(message, "Yes"), answer(id, "end_turn")],
        );
        let persons: Vec<_> = said.iter().filter(|said| said.contains("person")).collect();
        assert_eq!(persons, [&format!("person {text}")]);
    }
}

/// The plugin tells of a turn on another way than the text comes. One it tells of only after a message was
/// taken changes nothing of that message, which its answer ends as any other.
#[test]
fn what_the_plugin_tells_later_leaves_it_taken() {
    let mut reader = open();
    told(&mut reader, &[reply("m1", "Of its own")]);
    // That turn's end, told late.
    let id = send(&mut reader, "hi");
    let said = told(&mut reader, &[reply("m2", "New")]);
    assert_eq!(said.iter().filter(|said| *said == "person hi").count(), 1);
    let over = short(&reader.over(How::Succeeded, false));
    assert!(!over.iter().any(|said| said.contains("person")), "{over:?}");
    assert!(reader.prompted());
    let said = told(&mut reader, &[error(id)]);
    assert!(
        said.len() == 1 && said[0].starts_with("ended Failed"),
        "{said:?}"
    );
}

/// A prompt that is freed had its turn, as the plugin says, even if the cancel is answered by an error.
#[test]
fn a_freed_prompts_message_was_taken() {
    let mut reader = open();
    let id = send(&mut reader, "hi");
    assert!(!reader.free(How::Succeeded).is_empty());
    let said = short(&events(&give(&mut reader, &error(id))));
    assert_eq!(said, ["person hi", "ended Done"]);
}
