//! What the reader makes of a conversation that opencode sends again (ADR 0341, step 7.2).
//!
//! Must not depend on: `app`, threads or a process.

use serde_json::{Value, json};

use super::super::loading::{Loaded, Loading, MAX_BYTES, MAX_EVENTS, MAX_PICTURES};
use super::{CHILD, ROOT, give};
use crate::sessions::driver::acp::connection::Sent;
use crate::sessions::driver::acp::handshake;
use crate::sessions::driver::event::call::ToolResult;
use crate::sessions::driver::event::images::{Image, Images, Source};
use crate::sessions::driver::event::incoming::Incoming;
use crate::sessions::driver::event::{Block, Event, Message};
use crate::sessions::driver::opencode::reader::{Gave, Own, Reader, Start, Told};

/// A reader that loads, its `initialize` answered and the plugin's word given, and the line it wrote.
fn greeted() -> (Reader, Value) {
    let mut reader = Reader::new("/work".into(), Some(ROOT.into())).with_earlier(true);
    let hello = |id| handshake::initialize(id, "1", None);
    let (id, _) = reader.send(Sent::Initialize, hello).unwrap();
    let gave = give(
        &mut reader,
        &json!({ "id": id, "result": {
            "protocolVersion": 1, "agentInfo": { "name": "OpenCode", "version": "2.6.7" } } }),
    );
    reader.word(true);
    let line = serde_json::from_str(&gave.reply[0]).unwrap();
    (reader, line)
}

fn update(update: Value) -> Value {
    json!({ "method": "session/update", "params": { "sessionId": ROOT, "update": update } })
}

fn chunk(kind: &str, message: &str, text: &str) -> Value {
    update(json!({ "sessionUpdate": kind, "messageId": message,
        "content": { "type": "text", "text": text } }))
}

fn loaded(gave: &Gave) -> Option<&Loaded> {
    gave.told.iter().find_map(|told| match told {
        Told::Own(Own::Loaded(loaded)) => Some(&**loaded),
        _ => None,
    })
}

/// What the events say, in short.
fn said(loaded: &Loaded) -> Vec<String> {
    let of = |event: &Event| match event {
        Event::User { message, .. } => match (&message.text, message.results.first()) {
            (Some(text), _) => format!("person: {text}"),
            (None, Some(result)) => format!("gave: {} {}", result.text, result.error),
            (None, None) => "nothing".into(),
        },
        Event::Message(message) => match &message.blocks[..] {
            [Block::Text(text)] => format!("agent: {text}"),
            [Block::Thinking { text, .. }] => format!("thought: {text}"),
            [Block::ToolUse { call, .. }] => format!("call: {}", call.name),
            _ => "other".into(),
        },
        Event::Compacted(_) => "compacted".into(),
        event => format!("{event:?}"),
    };
    loaded.events.iter().map(of).collect()
}

/// Nothing is told of the earlier turns while they come; then they come first, whole and in order, with the
/// last message's end, before the session is ready.
#[test]
fn a_load_gives_its_turns_at_once_before_the_session_is_ready() {
    let (mut reader, line) = greeted();
    assert_eq!(line["method"], "session/load");
    assert_eq!(line["params"]["sessionId"], ROOT);
    let call = |status: &str, more: Value| {
        let mut call = json!({ "sessionUpdate": "tool_call_update", "toolCallId": "c1",
            "name": "shell", "title": "ls", "kind": "execute", "status": status,
            "rawInput": { "command": "ls; exit 3" } });
        call.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        update(call)
    };
    let listed = json!({ "type": "content", "content": { "type": "text", "text": "one.txt" } });
    let failed = json!({ "metadata": { "status": "completed", "truncated": false, "exit": 3 } });
    let ended = json!({ "content": [listed], "rawOutput": failed });
    let lines = [
        chunk("user_message_chunk", "u1", "How many files?"),
        chunk("agent_thought_chunk", "a1", "I look."),
        call("pending", json!({ "sessionUpdate": "tool_call" })),
        call("completed", ended),
        chunk("agent_message_chunk", "a2", "There is "),
        chunk("agent_message_chunk", "a2", "one file."),
        chunk("user_message_chunk", "u2", "Thanks"),
        chunk("agent_message_chunk", "a3", "Any time."),
    ];
    for line in &lines {
        let gave = give(&mut reader, line);
        assert_eq!(gave, Gave::default(), "{line}");
    }
    assert!(!reader.takes_messages(), "it is not open");
    let gave = give(&mut reader, &json!({ "id": line["id"], "result": {} }));
    let turns = loaded(&gave).expect("the turns");
    assert_eq!(
        said(turns),
        [
            "person: How many files?",
            "thought: I look.",
            "call: shell",
            "gave: one.txt true",
            "agent: There is one file.",
            "person: Thanks",
            "agent: Any time.",
        ]
    );
    assert!(!turns.cut);
    assert!(matches!(gave.told[0], Told::Own(Own::Loaded(_))));
    assert!(
        matches!(gave.told[1], Told::Event(Event::Ready { .. })),
        "{gave:?}"
    );
    assert!(gave.told.contains(&Told::Own(Own::Start(Start::Ready))));
    // What comes from now on is the session's as it goes.
    let gave = give(&mut reader, &chunk("agent_message_chunk", "a4", "Now"));
    assert!(
        gave.told
            .iter()
            .any(|told| matches!(told, Told::Event(Event::Partial(_))))
    );
}

/// Another conversation's turns are not shown as this one's.
#[test]
fn a_load_answered_for_another_conversation_or_refused_gives_no_turns() {
    for answer in [
        json!({ "result": { "sessionId": CHILD } }),
        json!({ "error": { "code": -32602, "message": "session not found" } }),
    ] {
        let (mut reader, line) = greeted();
        give(&mut reader, &chunk("agent_message_chunk", "a1", "Hi"));
        let mut answer = answer;
        answer["id"] = line["id"].clone();
        let gave = give(&mut reader, &answer);
        assert_eq!(loaded(&gave), None, "{gave:?}");
        assert!(
            gave.told
                .iter()
                .any(|told| matches!(told, Told::Own(Own::Start(Start::Failed(_)))))
        );
        assert!(
            !gave.told.iter().any(|told| matches!(told, Told::Event(_))),
            "{gave:?}"
        );
    }
}

/// Nothing may ask before the session is open: it is refused, and not lost.
#[test]
fn a_request_among_the_earlier_turns_is_refused() {
    let (mut reader, _) = greeted();
    let gave = give(
        &mut reader,
        &json!({ "id": 7, "method": "session/request_permission", "params": {
            "sessionId": ROOT,
            "toolCall": { "toolCallId": "c1", "title": "bash", "kind": "execute",
                "rawInput": { "command": "rm x" } },
            "options": [
                { "optionId": "once", "name": "Allow", "kind": "allow_once" },
                { "optionId": "reject", "name": "Reject", "kind": "reject_once" }] } }),
    );
    assert_eq!(gave.told, Vec::new());
    assert_eq!(gave.reply.len(), 1, "{gave:?}");
    let reply: Value = serde_json::from_str(&gave.reply[0]).unwrap();
    assert_eq!(reply["id"], 7);
    assert_eq!(reply["result"]["outcome"]["optionId"], "reject", "{reply}");
}

fn person(text: &str) -> Event {
    Event::User {
        message: Incoming {
            text: Some(text.into()),
            ..Incoming::default()
        },
        origin: Default::default(),
    }
}

fn agent(text: String) -> Event {
    Event::Message(Message {
        id: "m".into(),
        uuid: None,
        parent: None,
        blocks: vec![Block::Text(text)],
        usage: None,
    })
}

/// The newest turns are kept, from a message of the person's, and the others counted.
#[test]
fn a_long_conversation_keeps_its_newest_turns() {
    let mut loading = Loading::default();
    for turn in 0..10 {
        loading.keep(person(&format!("turn {turn}")));
        loading.keep(agent("x".repeat(MAX_BYTES / 4)));
    }
    let kept = loading.loaded();
    assert!(kept.cut);
    assert_eq!(kept.events.first(), Some(&person("turn 7")));
    assert_eq!((kept.events.len(), kept.prompts_left_out), (6, 7));

    let mut loading = Loading::default();
    for _ in 0..MAX_EVENTS + 5 {
        loading.keep(agent("x".into()));
    }
    let kept = loading.loaded();
    assert_eq!(
        (kept.events.len(), kept.cut, kept.prompts_left_out),
        (MAX_EVENTS, true, 0)
    );

    // One longer than all that is kept is shown.
    let mut loading = Loading::default();
    loading.keep(person("why"));
    loading.keep(agent("x".repeat(MAX_BYTES + 1)));
    let kept = loading.loaded();
    assert_eq!((kept.events.len(), kept.prompts_left_out), (1, 1));
}

fn gave(image: Image) -> ToolResult {
    ToolResult {
        tool_use_id: "c1".into(),
        error: false,
        end: crate::sessions::driver::event::command::End::NoError,
        text: String::new(),
        cut: false,
        lines: 0,
        patch: Vec::new(),
        changed: (0, 0),
        images: Images {
            read: vec![image],
            ..Images::default()
        },
    }
}

/// The oldest pictures lose their bytes, and the turns stay.
#[test]
fn pictures_have_their_own_limit() {
    let bytes: std::sync::Arc<[u8]> = vec![0; MAX_PICTURES / 2].into();
    let mut loading = Loading::default();
    for _ in 0..3 {
        let image = Image {
            source: Source::Unreadable,
            name: None,
            bytes: Some(bytes.clone()),
            sent: None,
        };
        loading.keep(Event::User {
            message: Incoming {
                results: vec![gave(image)],
                ..Incoming::default()
            },
            origin: Default::default(),
        });
    }
    let kept = loading.loaded();
    let has: Vec<bool> = (kept.events.iter())
        .map(|event| match event {
            Event::User { message, .. } => message.results[0].images.read[0].bytes.is_some(),
            _ => false,
        })
        .collect();
    assert_eq!(has, [false, true, true]);
    assert!(!kept.cut);
}
