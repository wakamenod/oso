//! The reader made again from a host's log (ADR 0341, step 7.4): it goes on as the one before would have.
//!
//! Must not depend on: `app`, threads or a process.

use serde_json::{Value, json};

use super::{ROOT, call, chunk, give, own, reader};
use crate::sessions::driver::acp::connection::Sent;
use crate::sessions::driver::acp::handshake;
use crate::sessions::driver::event::Event;
use crate::sessions::driver::event::ask::QuestionAnswer;
use crate::sessions::driver::opencode::reader::again::{Again, Logged, NotOver};
use crate::sessions::driver::opencode::reader::{Own, Reader, Told};

/// A host's log: whose each line is.
#[derive(Default)]
pub(super) struct Log(Vec<(bool, String)>, Vec<Told>);

impl Log {
    /// The oso before wrote `line`.
    pub(super) fn oso(&mut self, line: impl Into<String>) {
        self.0.push((true, line.into()));
    }

    /// opencode wrote `line`, which `reader` reads, and writes what it answers by itself.
    pub(super) fn opencode(&mut self, reader: &mut Reader, line: &Value) {
        self.0.push((false, line.to_string()));
        let gave = give(reader, line);
        self.1 = gave.told;
        for reply in gave.reply {
            self.oso(reply);
        }
    }

    /// What opencode's last line told.
    pub(super) fn gave(&self) -> &[Told] {
        &self.1
    }

    pub(super) fn again(&self) -> Result<Again, NotOver> {
        let lines = (1..).zip(&self.0).map(|(seq, (oso, line))| match oso {
            true => Logged::Oso(seq, line.as_bytes()),
            false => Logged::Opencode(seq, line.as_bytes()),
        });
        Reader::made_again(lines, true)
    }
}

/// A session open and ready, with its log.
pub(super) fn open() -> (Reader, Log) {
    let (mut reader, mut log) = (reader(), Log::default());
    let (id, line) = reader
        .send(Sent::Initialize, |id| handshake::initialize(id, "1", None))
        .unwrap();
    log.oso(line);
    let info = json!({ "name": "OpenCode", "version": "2.6.7" });
    let hello = json!({ "id": id, "result": { "protocolVersion": 1, "agentInfo": info } });
    log.opencode(&mut reader, &hello);
    log.opencode(&mut reader, &json!({ "id": id + 1, "result": {} }));
    reader.word(true);
    (reader, log)
}

fn prompt(reader: &mut Reader, log: &mut Log, text: &str) -> u64 {
    let line = reader.message(text).unwrap();
    let id = serde_json::from_str::<Value>(&line).unwrap()["id"].clone();
    log.oso(line);
    id.as_u64().unwrap()
}

fn ask(id: u64, call: &str) -> Value {
    json!({ "id": id, "method": "session/request_permission", "params": {
        "sessionId": ROOT,
        "toolCall": { "toolCallId": call, "name": "shell", "title": "ls", "kind": "execute",
            "status": "pending", "rawInput": { "command": "ls" },
            "_meta": {} },
        "options": [
            { "optionId": "once", "kind": "allow_once", "name": "Allow" },
            { "optionId": "no", "kind": "reject_once", "name": "Reject" },
        ],
    }})
}

fn text(again: &Again) -> Vec<String> {
    let one = |(_, told): &(u64, Told)| match told {
        Told::Event(Event::Wrote(text)) => Some(format!("wrote {text}")),
        Told::Event(Event::Message(_)) => Some("message".to_owned()),
        Told::Event(Event::Request(request)) => Some(format!("asks {}", request.id())),
        Told::Event(Event::Cancel(_)) => Some("cancel".to_owned()),
        Told::Event(Event::TurnEnded { .. }) => Some("end".to_owned()),
        Told::Own(own @ (Own::Ask(_) | Own::Form(_) | Own::Start(_))) => Some(format!("{own:?}")),
        _ => None,
    };
    again.told.iter().filter_map(one).collect()
}

/// In a text: what comes next goes on in the same block, and its end ends the turn.
#[test]
fn a_turn_under_way_goes_on() {
    let (mut before, mut log) = open();
    let id = prompt(&mut before, &mut log, "hello");
    log.opencode(
        &mut before,
        &own(&chunk("agent_message", Some("msg_1"), "one ")),
    );
    let again = log.again().unwrap();
    assert_eq!(text(&again), ["wrote hello"]);
    assert_eq!(again.reply, Vec::<String>::new());
    let mut reader = again.reader;
    assert!(reader.prompted());
    assert!(!reader.takes_messages(), "the plugin has not come");
    assert_eq!(reader.word(true), None);
    assert_eq!(reader.message("second"), None, "one prompt at a time");
    let more = own(&chunk("agent_message", Some("msg_1"), "two"));
    assert_eq!(give(&mut reader, &more), give(&mut before, &more));
    let end = json!({ "id": id, "result": { "stopReason": "end_turn" } });
    assert_eq!(give(&mut reader, &end), give(&mut before, &end));
    assert_eq!(
        prompt(&mut reader, &mut log, "next"),
        id + 1,
        "no number twice"
    );
}

/// How a command ended is read from the log as it was from opencode, though its call began before.
#[test]
fn a_command_that_failed_is_an_error_from_the_log_too() {
    let (mut before, mut log) = open();
    prompt(&mut before, &mut log, "hello");
    for (id, command, exit) in [("a", "exit 3", 3), ("b", "rg x", 1), ("c", "ls", 0)] {
        let runs = json!({ "name": "shell", "rawInput": { "command": command } });
        log.opencode(&mut before, &own(&call(id, "in_progress", &runs)));
        let ended = json!({ "rawOutput": { "metadata": { "exit": exit } } });
        log.opencode(&mut before, &own(&call(id, "completed", &ended)));
    }
    let told = log.again().unwrap().told;
    let errors: Vec<bool> = (told.iter())
        .filter_map(|(_, told)| match told {
            Told::Event(Event::User { message, .. }) => Some(message.results.first()?.error),
            _ => None,
        })
        .collect();
    assert_eq!(errors, [true, false, false]);
}

/// Questions still open are asked again, and the answer given then goes to their form.
#[test]
fn open_questions_are_told_again() {
    let form = json!({ "id": 0, "method": "elicitation/create", "params": {
        "mode": "form", "sessionId": ROOT, "toolCallId": "q", "message": "Questions",
        "requestedSchema": { "type": "object", "required": [], "properties": {
            "q0": { "type": "string", "title": "Pick", "description": "Which?",
                "oneOf": [{ "const": "A", "title": "A" }] },
            "q0_custom": { "type": "string" },
        } },
    }});
    let (mut before, mut log) = open();
    prompt(&mut before, &mut log, "hello");
    let named = json!({ "name": "question", "rawInput": {} });
    log.opencode(&mut before, &own(&call("q", "in_progress", &named)));
    log.opencode(&mut before, &form);
    let again = log.again().unwrap();
    assert_eq!(text(&again), ["wrote hello", "message", "asks 0"]);
    let answers = [QuestionAnswer {
        question: "Which?".to_owned(),
        picked: vec!["A".to_owned()],
        own: None,
    }];
    let mut reader = again.reader;
    let line = reader.accept("0", &answers).expect("it is open");
    assert_eq!(Some(&line), before.accept("0", &answers).as_ref());
    // Answered, they are not asked by the oso after.
    log.oso(line);
    assert_eq!(text(&log.again().unwrap()), ["wrote hello", "message"]);
}

/// Of three requests the one still open is told, and its first id answers it.
#[test]
fn only_an_open_request_is_told() {
    let (mut before, mut log) = open();
    prompt(&mut before, &mut log, "hello");
    log.opencode(&mut before, &ask(0, "a"));
    log.oso(before.allow("0").unwrap());
    log.opencode(&mut before, &ask(1, "b"));
    log.opencode(
        &mut before,
        &json!({ "method": "$/cancel_request", "params": { "requestId": 1 } }),
    );
    log.opencode(&mut before, &ask(2, "c"));
    let again = log.again().unwrap();
    assert_eq!(text(&again).last().unwrap(), "asks 2", "{:?}", again.told);
    assert_eq!(
        text(&again)
            .iter()
            .filter(|text| text.starts_with("asks"))
            .count(),
        1
    );
    assert_eq!(again.reply, Vec::<String>::new());
    let mut reader = again.reader;
    assert_eq!(reader.allow("0"), None);
    assert_eq!(reader.allow("2"), before.allow("2"));
}

/// How many calls the oso before refused counts in the end of its turn.
#[test]
fn a_refusal_before_counts() {
    let (mut before, mut log) = open();
    let id = prompt(&mut before, &mut log, "hello");
    log.opencode(&mut before, &ask(0, "a"));
    log.oso(before.reject("0").unwrap());
    let end = json!({ "id": id, "result": { "stopReason": "cancelled" } });
    let mut reader = log.again().unwrap().reader;
    assert_eq!(give(&mut reader, &end), give(&mut before, &end));
}

/// A cancel before reads as an interruption, and what is asked until the end is answered.
#[test]
fn a_cancel_before_holds() {
    let (mut before, mut log) = open();
    let id = prompt(&mut before, &mut log, "hello");
    log.opencode(&mut before, &ask(0, "a"));
    before.cancel().into_iter().for_each(|line| log.oso(line));
    let mut reader = log.again().unwrap().reader;
    assert_eq!(
        give(&mut reader, &ask(1, "b")),
        give(&mut before, &ask(1, "b"))
    );
    let end = json!({ "id": id, "result": { "stopReason": "cancelled" } });
    assert_eq!(give(&mut reader, &end), give(&mut before, &end));
}

/// What the oso before had to answer by itself, and did not, is answered now; what it did is not.
#[test]
fn what_no_one_answered_is_answered_once() {
    let (mut before, mut log) = open();
    let unserved = |id: u64| json!({ "id": id, "method": "fs/read_text_file", "params": {} });
    log.opencode(&mut before, &unserved(5));
    assert_eq!(log.again().unwrap().reply, Vec::<String>::new());
    log.0.push((false, unserved(6).to_string()));
    let reply = log.again().unwrap().reply;
    assert_eq!(reply.len(), 1);
    assert_eq!(serde_json::from_str::<Value>(&reply[0]).unwrap()["id"], 6);
}

/// The log of a start up to its request for a conversation, a new one if `new`, which has no answer.
fn asked_for(new: bool) -> (Log, Value) {
    let (_, mut log) = open();
    log.0.pop();
    let (_, line) = log.0.pop().unwrap();
    let mut asked: Value = serde_json::from_str(&line).unwrap();
    if new {
        asked["method"] = json!("session/new");
        asked["params"].as_object_mut().unwrap().remove("sessionId");
    }
    log.oso(asked.to_string());
    (log, asked["id"].clone())
}

fn never_opened(log: &Log) -> bool {
    log.again().unwrap_err().never_opened
}

/// A start that was not over is not taken over, and its log shows whether opencode opened a conversation.
#[test]
fn a_start_that_was_not_over_gives_no_reader() {
    let (mut log, id) = asked_for(true);
    assert!(never_opened(&log), "asked for, with no answer");
    // Not known: refused for good, or an answer that names no session oso can use.
    for answer in [
        json!({ "id": id, "error": { "code": -32603, "message": "no" } }),
        json!({ "id": id, "result": {} }),
    ] {
        log.0.push((false, answer.to_string()));
        assert!(!never_opened(&log), "{answer}");
        log.0.pop();
    }
    // Refused for now: it is asked for again.
    let later = json!({ "id": id, "error": { "code": -32603, "message": "no",
        "data": { "errorName": "CatalogNotReady" } } });
    log.0.push((false, later.to_string()));
    assert!(never_opened(&log));
    log.0.truncate(1);
    assert!(never_opened(&log), "not asked for yet");
    assert!(never_opened(&Log::default()));
}

/// The conversation of a resume is there, whatever this process did with it.
#[test]
fn a_resume_that_was_not_over_is_of_an_opened_conversation() {
    assert!(!never_opened(&asked_for(false).0));
}

/// A session that was loaded: its earlier turns are not told again.
#[test]
fn what_a_load_before_sent_is_left_out() {
    let (mut before, mut log) = (reader().with_earlier(true), Log::default());
    let hello = |id| handshake::initialize(id, "1", None);
    let (id, line) = before.send(Sent::Initialize, hello).unwrap();
    log.oso(line);
    let info = json!({ "name": "OpenCode", "version": "2.6.7" });
    let hello = json!({ "id": id, "result": { "protocolVersion": 1, "agentInfo": info } });
    log.opencode(&mut before, &hello);
    log.opencode(
        &mut before,
        &own(&chunk("user_message", Some("msg_0"), "earlier")),
    );
    log.opencode(
        &mut before,
        &own(&chunk("agent_message", Some("msg_1"), "said")),
    );
    log.opencode(&mut before, &json!({ "id": id + 1, "result": {} }));
    let again = log.again().unwrap();
    assert_eq!(text(&again), Vec::<String>::new());
    assert!(!(again.told.iter()).any(|(_, told)| matches!(told, Told::Own(Own::Loaded(_)))));
}

/// The answer to a prompt names its turn's end, the same to each oso that reads it, and no two alike.
#[test]
fn an_end_has_the_same_name_when_it_is_read_again() {
    let (mut before, mut log) = open();
    let mut names = Vec::new();
    for word in ["one", "two"] {
        let id = prompt(&mut before, &mut log, word);
        log.opencode(
            &mut before,
            &json!({ "id": id, "result": { "stopReason": "end_turn" } }),
        );
        names.push(Some(format!("prompt-{id}")));
    }
    let told = log.again().unwrap().told;
    let ends: Vec<_> = (told.into_iter())
        .filter_map(|(_, told)| match told {
            Told::Event(Event::TurnEnded { turn, .. }) => Some(turn.uuid),
            _ => None,
        })
        .collect();
    assert_eq!(ends, names);
}

/// A host drops what an earlier turn said, but keeps the last prompt's line: the next one has a number that no prompt had,
/// so that nothing said of an earlier one is taken for it. What says that a message was taken names its prompt too.
#[test]
fn a_prompt_after_a_log_that_was_cut_has_a_name_of_its_own() {
    let (mut before, mut log) = open();
    let mut names = Vec::new();
    for word in ["one", "two", "three"] {
        let from = log.0.len();
        let id = prompt(&mut before, &mut log, word);
        let end = json!({ "id": id, "result": { "stopReason": "end_turn" } });
        log.opencode(&mut before, &end);
        names.push(before.last_prompt().unwrap());
        assert_eq!(names.last(), Some(&format!("prompt-{id}")));
        let taken = log.gave().iter().find_map(|told| match told {
            Told::Event(Event::User { message, .. }) => message.prompt,
            _ => None,
        });
        assert_eq!(taken.map(|number| u64::from(number.get())), Some(id));
        if word != "three" {
            log.0.truncate(from);
        }
    }
    let mut reader = log.again().unwrap().reader;
    assert_eq!(reader.last_prompt().as_ref(), names.last());
    reader.word(true);
    prompt(&mut reader, &mut log, "next");
    let next = reader.last_prompt().unwrap();
    assert!(!names.contains(&next), "{next} of {names:?}");
}

/// Open, but its first message had not gone: it takes one once the plugin is back, and sends none itself.
#[test]
fn a_session_open_with_nothing_sent_takes_messages_once_the_plugin_is_back() {
    let (_, log) = open();
    let mut reader = log.again().unwrap().reader;
    assert!(!reader.takes_messages());
    assert_eq!(reader.word(true), None);
    assert!(reader.takes_messages());
}
