//! Tests of what reads and writes one process's lines: Claude's are its driver's byte for byte,
//! and opencode's are made only when its connection can take them.
//!
//! Must not depend on: `app`, files or processes.

use serde_json::{Value, json};

use super::*;
use crate::sessions::driver::acp::tests::RECORDED;
use crate::sessions::driver::event::ask;
use crate::sessions::driver::opencode::reader::{Own, Start};

const ROOT: &str = "ses_0000000000abcdefABCDEF0001";

fn opencode() -> (Talk, Arc<Mutex<Reader>>) {
    let reader = Arc::new(Mutex::new(Reader::new("/work".to_owned(), None)));
    (Talk::Opencode(Arc::clone(&reader)), reader)
}

/// Line `n` of the recorded ones.
fn recorded(n: usize) -> &'static [u8] {
    RECORDED.lines().nth(n).expect("a line").as_bytes()
}

fn read(talk: &Talk, line: &[u8]) -> (Vec<Event>, Vec<String>) {
    let mut events = Vec::new();
    let reply = talk.read(line, |event| events.push(event)).expect("read");
    (events, reply)
}

/// A talk whose session is open: the recorded handshake.
fn open() -> Talk {
    let (talk, _) = opencode();
    talk.first().expect("the first line");
    let (_, reply) = read(&talk, recorded(0));
    assert_eq!(value(&reply[0])["method"], "session/new");
    let (events, _) = read(&talk, recorded(1));
    assert!(matches!(events[0], Event::Ready { .. }), "{events:?}");
    assert_eq!(talk.message("go"), None, "no word yet");
    assert_eq!(talk.word(true), None, "no first message");
    talk
}

fn value(line: &str) -> Value {
    assert!(line.ends_with('\n'));
    serde_json::from_str(line).expect("one JSON line")
}

fn allow(with: With) -> Reply {
    Reply::Allow {
        tool: "shell".into(),
        input: json!({}),
        with,
    }
}

#[test]
fn claudes_lines_are_its_drivers() {
    let (driver, talk) = (Lines::Claude, Talk::from(Lines::Claude));
    assert_eq!(talk.plain(), Some(driver));
    assert_eq!(talk.first(), Some(driver.first()));
    assert_eq!(talk.message("go\non"), Some(driver.message("go\non")));
    for request in [
        Request::Initialize,
        Request::Interrupt,
        Request::GetUsage,
        Request::RemoteControl,
    ] {
        assert_eq!(talk.request(7, request), Some(driver.request(7, request)));
    }
    for reply in [
        allow(With::Nothing),
        Reply::Deny("no".into()),
        Reply::Refuse("none".into()),
    ] {
        let line = driver.answer("a", reply.clone());
        assert_eq!(talk.answer("a", reply), Some(line));
    }
    for line in [
        &br#"{"type":"system","subtype":"bridge_state"}"#[..],
        b"{",
        b"",
    ] {
        assert_eq!(read(&talk, line), (vec![driver.parse(line)], Vec::new()));
    }
}

#[test]
fn opencodes_message_waits_for_a_conversation_and_for_the_last_answer() {
    let (talk, _) = opencode();
    assert_eq!(talk.plain(), None);
    assert_eq!(talk.message("go"), None, "no conversation yet");
    assert_eq!(talk.request(0, Request::Interrupt), None);
    let talk = open();
    let sent = value(&talk.message("go").expect("a message"));
    assert_eq!(
        (&sent["method"], &sent["id"]),
        (&json!("session/prompt"), &json!(3))
    );
    assert_eq!(sent["params"]["sessionId"], ROOT);
    assert_eq!(talk.message("more"), None, "one at a time");
    let (events, _) = read(&talk, recorded(18));
    assert!(matches!(events.last(), Some(Event::Opencode(_))));
    assert!(
        events
            .iter()
            .any(|event| matches!(event, Event::TurnEnded { .. }))
    );
    assert!(talk.message("more").is_some());
}

/// The first message goes by itself, and none while the plugin's word does not stand.
#[test]
fn a_message_needs_the_plugins_word_at_every_moment() {
    let reader = Reader::new("/work".to_owned(), None).starting(Some("go".to_owned()));
    let talk = Talk::Opencode(Arc::new(Mutex::new(reader)));
    talk.first().expect("the first line");
    assert_eq!(talk.again(), None, "nothing was refused");
    read(&talk, recorded(0));
    read(&talk, recorded(1));
    let first = value(&talk.word(true).expect("the first message"));
    assert_eq!(first["method"], "session/prompt");
    assert_eq!(first["params"]["prompt"][0]["text"], "go");
    read(&talk, recorded(18));
    assert_eq!(talk.word(false), None);
    assert_eq!(talk.message("more"), None, "the plugin is away");
    assert_eq!(talk.word(true), None);
    assert!(talk.message("more").is_some());
}

/// Refused as opencode is not ready, `session/new` goes once more; the word may come first.
#[test]
fn a_session_is_asked_for_again_and_its_first_message_goes_with_the_answer() {
    let reader = Reader::new("/work".to_owned(), None).starting(Some("go".to_owned()));
    let talk = Talk::Opencode(Arc::new(Mutex::new(reader)));
    talk.first().expect("the first line");
    read(&talk, recorded(0));
    assert_eq!(talk.word(true), None, "no session yet");
    let refused = json!({ "id": 2, "error": { "code": -32603, "message": "x",
        "data": { "errorName": "CatalogNotReady" } } });
    let (events, reply) = read(&talk, refused.to_string().as_bytes());
    let waits = Event::Opencode(Box::new(Own::Start(Start::Waits)));
    assert_eq!((events.last(), reply.len()), (Some(&waits), 0));
    let again = value(&talk.again().expect("once more"));
    assert_eq!(
        (&again["method"], &again["id"]),
        (&json!("session/new"), &json!(3))
    );
    let opened = json!({ "id": 3, "result": { "sessionId": ROOT } });
    let (events, reply) = read(&talk, opened.to_string().as_bytes());
    assert!(matches!(events[0], Event::Ready { .. }));
    let ready = Event::Opencode(Box::new(Own::Start(Start::Ready)));
    assert_eq!(events.last(), Some(&ready));
    assert_eq!(value(&reply[0])["method"], "session/prompt");
}

/// The permission request of the recorded lines, its call's updates before it.
fn asked(talk: &Talk) -> String {
    let mut id = None;
    for n in 2..8 {
        for event in read(talk, recorded(n)).0 {
            if let Event::Request(request) = event
                && let ask::Request::Asked(asked) = *request
            {
                id = Some(asked.request_id);
            }
        }
    }
    id.expect("a request")
}

#[test]
fn an_allow_goes_only_as_it_was_asked_and_a_closed_request_gets_no_line() {
    let chosen = |line: &str| value(line)["result"]["outcome"].clone();
    let talk = open();
    let id = asked(&talk);
    let line = talk.answer(&id, allow(With::Nothing)).expect("an answer");
    let allowed = chosen(&line);
    assert_eq!(allowed["outcome"], "selected");
    assert_eq!(talk.answer(&id, allow(With::Nothing)), None, "it is closed");

    // Whatever cannot be given as it was asked is refused, and never allowed.
    let edited = With::Answers(vec![ask::QuestionAnswer {
        question: "q".into(),
        picked: vec!["a".into()],
        own: None,
    }]);
    for reply in [
        allow(edited),
        Reply::Deny("no".into()),
        Reply::Refuse("none".into()),
    ] {
        let talk = open();
        let id = asked(&talk);
        let line = talk.answer(&id, reply).expect("an answer");
        assert_ne!(chosen(&line), allowed);
    }
}

#[test]
fn an_interrupt_cancels_the_turn_and_each_open_request() {
    let talk = open();
    talk.message("go").expect("a message");
    let id = asked(&talk);
    let lines = talk.request(9, Request::Interrupt).expect("a cancel");
    let lines: Vec<&str> = lines.split_inclusive('\n').collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(value(lines[0])["method"], "session/cancel");
    assert_eq!(value(lines[1])["result"]["outcome"]["outcome"], "cancelled");
    assert_eq!(talk.answer(&id, allow(With::Nothing)), None);
}

#[test]
fn opencode_has_no_line_for_what_only_claude_has() {
    let talk = open();
    for request in [
        Request::GetUsage,
        Request::UsageReport { breakdown: true },
        Request::RemoteControl,
        Request::SideQuestion,
    ] {
        assert_eq!(talk.request(1, request), None, "{request:?}");
    }
}

/// A half changed reader is not taken again: nothing is read or written with it.
#[test]
fn a_poisoned_reader_is_broken() {
    let (talk, reader) = opencode();
    let poisoned = std::thread::spawn(move || {
        let _held = reader.lock().unwrap();
        panic!("while it changes");
    });
    assert!(poisoned.join().is_err());
    assert_eq!(talk.read(recorded(0), |_| ()), Err(Broken));
    assert_eq!(talk.first(), None);
    assert_eq!(talk.message("go"), None);
    assert_eq!(talk.answer("n1", Reply::Deny("no".into())), None);
}

/// Claude's takes the id it is given; opencode's makes its own, as its handshake says that it takes one (ADR 0303).
#[test]
fn a_steer_has_the_id_given_on_claude_alone() {
    let claude = Talk::from(Lines::Claude);
    let steer = claude.steer("go on", || Some("i".to_owned()));
    let line = Lines::Claude.steer("go on", "i");
    assert_eq!(steer, Some((line, "i".to_owned())));
    assert_eq!(claude.steer("go on", || None), None);
    assert_eq!(claude.read_on(), None);
    let opencode = open();
    let id = || panic!("it needs none");
    assert!(opencode.steers() && !claude.steers());
    let (line, its) = opencode.steer("go on", id).expect("a line");
    assert!(line.contains("_session/steering"), "{line}");
    assert_eq!(its, "steer-3");
}
