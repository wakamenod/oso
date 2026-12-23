//! Tests of ACP's lines (ADR 0341): the fixtures read as they should, each limit held, and
//! what oso writes.
//!
//! Must not depend on: `app`, threads or a process; these tests drive the pure part only.

use serde_json::{Value, json};

use super::fields::{Change, List, MAX_FIELD, MAX_PATH, MAX_RAW, Raw, Text};
use super::handshake::{self, Open};
use super::options::{self, About, Setting};
use super::prompt::{self, Stop};
use super::tools::{Block, Kind, MAX_PICTURE, MAX_PIECES, Piece, Status, ToolCall};
use super::update::{Stage, Update};
use super::*;

mod requests;

pub(crate) const RECORDED: &str = include_str!("fixtures/recorded.jsonl");
pub(crate) const PUBLISHED: &str = include_str!("fixtures/published.jsonl");
const SESSION: &str = "ses_0000000000abcdefABCDEF0001";

fn lines(fixture: &str) -> Vec<Line> {
    (fixture.lines())
        .map(|line| parse(line.as_bytes()))
        .collect()
}

fn read(value: &Value) -> Line {
    parse(value.to_string().as_bytes())
}

/// The updates of a fixture, in order.
fn updates(fixture: &str) -> Vec<Update> {
    let updates = lines(fixture).into_iter().filter_map(|line| match line {
        Line::Update(notice) => {
            assert_eq!(notice.session, SESSION);
            Some(notice.update)
        }
        _ => None,
    });
    updates.collect()
}

fn update(fields: Value) -> Update {
    let line = read(&json!({
        "jsonrpc": "2.0",
        "method": "session/update",
        "params": { "sessionId": "s", "update": fields },
    }));
    match line {
        Line::Update(notice) => notice.update,
        other => panic!("no update: {other:?}"),
    }
}

fn call(fields: Value) -> ToolCall {
    let mut object = json!({ "sessionUpdate": "tool_call", "toolCallId": "c" });
    for (key, value) in fields.as_object().into_iter().flatten() {
        object[key] = value.clone();
    }
    match update(object) {
        Update::Tool(call) => *call,
        other => panic!("no call: {other:?}"),
    }
}

/// What oso wrote, which must be one line.
fn wrote(line: &str) -> Value {
    assert_eq!(line.matches('\n').count(), 1);
    assert!(line.ends_with('\n'));
    let value: Value = serde_json::from_str(line).expect("one JSON value");
    assert_eq!(value["jsonrpc"], "2.0");
    value
}

fn text(text: &str) -> Text {
    Text::new(text, usize::MAX)
}

/// The results of the answers of the recorded fixture.
fn results() -> Vec<Result<Value, Failure>> {
    let answers = lines(RECORDED).into_iter().filter_map(|line| match line {
        Line::Answer { id, outcome } => {
            assert!(id.is_some());
            Some(outcome)
        }
        _ => None,
    });
    answers.collect()
}

#[test]
fn every_recorded_line_is_known() {
    for (line, read) in RECORDED.lines().zip(lines(RECORDED)) {
        match read {
            Line::Other { method, .. } => assert!(method.starts_with("opencode/"), "{line}"),
            Line::Update(notice) => {
                assert!(!matches!(notice.update, Update::Other(_)), "{line}");
            }
            Line::Unserved { .. } | Line::Unreadable { .. } => {
                panic!("not read: {line}")
            }
            _ => {}
        }
    }
}

#[test]
fn the_handshakes_answers_are_read() {
    let results = results();
    let agent = handshake::agent(results[0].as_ref().unwrap()).unwrap();
    assert_eq!(agent.protocol, Some(handshake::PROTOCOL));
    assert_eq!(
        (agent.name, agent.version),
        (text("OpenCode"), text("2.6.7"))
    );
    assert!(agent.load && agent.resume && agent.fork && agent.close && agent.images);
    assert_eq!(agent.logins.read[0].id, "opencode-login");

    let opened = handshake::opened(results[1].as_ref().unwrap()).unwrap();
    assert_eq!(opened.session.as_deref(), Some(SESSION));
    let options = opened.options.unwrap().read;
    let about: Vec<_> = options.iter().map(|option| option.about.clone()).collect();
    assert_eq!(about, [About::Model, About::Effort, About::Mode]);
    let Setting::Choice { now, choices } = &options[1].setting else {
        panic!("no choice");
    };
    assert_eq!(now.as_deref(), Some("default"));
    let values: Vec<_> = choices
        .read
        .iter()
        .map(|choice| choice.value.as_str())
        .collect();
    assert_eq!(values, ["low", "high", "default"]);

    assert_eq!(handshake::opened(&Value::Null), Some(Default::default()));
    assert_eq!(handshake::opened(&json!([])), None);
    assert_eq!(handshake::agent(&Value::Null), None);
    // What an agent does not say it serves, it does not.
    let bare = handshake::agent(&json!({ "protocolVersion": 2 })).unwrap();
    assert_eq!(bare.protocol, Some(2));
    assert!(!(bare.load || bare.resume || bare.fork || bare.close || bare.images));
}

#[test]
fn a_turns_updates_are_read() {
    let updates = updates(RECORDED);
    let Update::Commands(commands) = &updates[0] else {
        panic!("no commands");
    };
    assert_eq!(commands.read[1].name, "greet");
    let Update::Person(chunk) = &updates[1] else {
        panic!("no message of the person's");
    };
    assert_eq!(chunk.block, Block::Text(text("write it")));
    let Update::Reply(chunk) = &updates[2] else {
        panic!("no reply");
    };
    assert_eq!(chunk.message.as_deref(), Some("msg_02"));
    assert_eq!(chunk.block, Block::Text(text("Writing ⟨it⟩.\n")));

    let Update::Tool(call) = &updates[3] else {
        panic!("no call");
    };
    assert_eq!(call.kind, Some(Kind::Execute));
    assert_eq!(call.status, Some(Status::Pending));
    assert_eq!(
        call.places.as_ref().unwrap().read[0].path,
        text("/work/probe")
    );
    let Update::ToolChanged(call) = &updates[5] else {
        panic!("no change of a call");
    };
    assert_eq!(call.status, Some(Status::Completed));
    // It says nothing of the kind, the title and the input, which stay.
    assert_eq!(
        (&call.kind, &call.title, &call.input),
        (&None, &None, &None)
    );
    let gave = &call.gave.as_ref().unwrap().read;
    assert_eq!(gave[..], [Piece::Block(Block::Text(text("(no output)")))]);

    let title = Update::Info {
        title: Change::To(text("Writes a file")),
    };
    assert_eq!(updates.last(), Some(&title));
}

#[test]
fn answers_to_prompts_and_failures_are_read() {
    let results = results();
    let done = prompt::ended(results[2].as_ref().unwrap());
    assert_eq!(done.why, Stop::Done);
    let tokens = done.tokens.unwrap();
    assert_eq!(
        (tokens.input, tokens.output, tokens.total),
        (Some(12), Some(3), Some(15))
    );
    assert_eq!(tokens.thought, None);
    let cancelled = prompt::ended(results[3].as_ref().unwrap());
    assert_eq!((cancelled.why, cancelled.tokens), (Stop::Cancelled, None));
    let failure = results[4].as_ref().unwrap_err();
    assert_eq!(failure.code, Some(-32602));
    assert!(!failure.signed_out());

    assert_eq!(prompt::ended(&Value::Null).why, Stop::Other(String::new()));
    let new = prompt::ended(&json!({ "stopReason": "paused" }));
    assert_eq!(new.why, Stop::Other("paused".to_owned()));
}

#[test]
fn a_compaction_is_read_as_published() {
    let updates = updates(PUBLISHED);
    let Update::Compaction(compaction) = &updates[2] else {
        panic!("no compaction");
    };
    assert_eq!(
        (&compaction.stage, &compaction.summary),
        (&Stage::Running, &Change::Same)
    );
    assert!(matches!(&updates[3], Update::Summary { id, .. } if id == "msg_04"));
    let Update::Compaction(compaction) = &updates[4] else {
        panic!("no compaction");
    };
    assert_eq!(compaction.stage, Stage::Completed);
    let whole = Block::Text(text("So far, a file."));
    assert!(matches!(&compaction.summary, Change::To(summary) if summary.read == [whole]));
    assert_eq!(compaction.error, Change::Same);
    let Update::Compaction(compaction) = &updates[5] else {
        panic!("no compaction");
    };
    assert_eq!(compaction.stage, Stage::Failed);
    assert_eq!(compaction.summary, Change::Cleared);
    assert_eq!(compaction.error, Change::To(text("No room")));
}

#[test]
fn what_a_compactions_update_leaves_out_or_clears_is_told_apart() {
    let read = |mut fields: Value| {
        fields["sessionUpdate"] = json!("compaction_update");
        fields["compactionId"] = json!("c");
        fields["status"] = json!("completed");
        match update(fields) {
            Update::Compaction(compaction) => (compaction.summary, compaction.error),
            other => panic!("no compaction: {other:?}"),
        }
    };
    assert_eq!(read(json!({})), (Change::Same, Change::Same));
    let cleared = json!({ "summary": null, "error": null });
    assert_eq!(read(cleared), (Change::Cleared, Change::Cleared));
    // No blocks are a summary of none, which clears it too.
    let empty = read(json!({ "summary": [] })).0;
    assert_eq!(empty, Change::To(List::default()));
    // One that cannot be read must not take away what there was.
    let odd = json!({ "summary": "text", "error": 3 });
    assert_eq!(read(odd), (Change::Same, Change::Same));
}

#[test]
fn updates_never_recorded_are_read_as_published() {
    let updates = updates(PUBLISHED);
    assert!(
        matches!(&updates[0], Update::Thought(chunk) if chunk.block == Block::Text(text("Hm.")))
    );
    let Update::Usage { used, size, cost } = &updates[1] else {
        panic!("no usage");
    };
    assert_eq!((*used, *size), (1200, 200_000));
    assert_eq!(cost.as_ref().unwrap().currency, "USD");
    assert_eq!(
        updates[6],
        Update::Info {
            title: Change::Same
        }
    );
    let Update::ToolChanged(call) = &updates[8] else {
        panic!("no change of a call");
    };
    let gave = &call.gave.as_ref().unwrap().read;
    assert!(matches!(&gave[0], Piece::Diff(diff) if diff.old == Some(text("a\n"))));
    assert!(matches!(&gave[1], Piece::Diff(diff) if diff.old.is_none()));
    assert!(
        matches!(&gave[2], Piece::Block(Block::Picture(picture)) if picture.mime == "image/png")
    );
    assert_eq!(gave[3], Piece::Other("terminal".to_owned()));
    assert_eq!(updates[9], Update::Other("plan".to_owned()));

    let signed_out = lines(PUBLISHED).into_iter().any(
        |line| matches!(line, Line::Answer { outcome: Err(failure), .. } if failure.signed_out()),
    );
    assert!(signed_out);
}

#[test]
fn a_line_that_is_no_message_is_unreadable() {
    let deep = format!("{}{}", "[".repeat(200), "]".repeat(200));
    let deep = format!(r#"{{"method":"m","params":{{"a":{deep}}}}}"#);
    for line in ["", "null", "[]", "{", r#"[{"method":"m"}]"#, "{} {}", &deep] {
        assert_eq!(
            parse(line.as_bytes()),
            Line::Unreadable { bytes: line.len() }
        );
    }
    assert_eq!(parse(b"{\"a\":\"\xff\"}"), Line::Unreadable { bytes: 9 });

    // Spaces, so that nothing but the length is wrong with it.
    let mut long = br#"{"method":"m"}"#.to_vec();
    long.resize(MAX_LINE, b' ');
    assert!(matches!(parse(&long), Line::Other { .. }));
    long.push(b' ');
    assert_eq!(
        parse(&long),
        Line::Unreadable {
            bytes: MAX_LINE + 1
        }
    );
}

#[test]
fn a_message_not_known_is_kept_by_its_name() {
    let line = read(&json!({ "method": "later/thing", "params": { "a": 1 } }));
    let Line::Other { method, params } = line else {
        panic!("known");
    };
    assert_eq!((method.as_str(), &params["a"]), ("later/thing", &json!(1)));
    // One that is known, but cannot be read, is too.
    for params in [
        json!({}),
        json!([]),
        json!({ "sessionId": "", "update": {} }),
    ] {
        let line = read(&json!({ "method": "session/update", "params": params }));
        assert!(matches!(line, Line::Other { method, .. } if method == "session/update"));
    }
    for line in [json!({}), json!({ "id": 1 }), json!({ "method": 3 })] {
        assert!(matches!(read(&line), Line::Other { method, .. } if method.is_empty()));
    }
    assert_eq!(update(json!({})), Update::Other(String::new()));
    let long = "x".repeat(MAX_NAME + 1);
    assert_eq!(
        update(json!({ "sessionUpdate": long })),
        Update::Other(long[1..].to_owned())
    );
    assert_eq!(
        call(json!({ "kind": "dream" })).kind,
        Some(Kind::Other("dream".to_owned()))
    );
}

#[test]
fn a_request_is_told_from_an_answer_by_its_method() {
    let ask = json!({ "id": 2, "method": "later/ask", "result": {} });
    assert!(matches!(
        read(&ask),
        Line::Unserved {
            id: Id::Number(2),
            ..
        }
    ));
    let answer = json!({ "id": 2, "result": null });
    let id = Some(Id::Number(2));
    assert_eq!(
        read(&answer),
        Line::Answer {
            id: id.clone(),
            outcome: Ok(Value::Null)
        }
    );
    // An error counts over a result, and a null one is none.
    let both = json!({ "id": 2, "result": {}, "error": { "code": 1, "message": "m" } });
    assert!(matches!(
        read(&both),
        Line::Answer {
            outcome: Err(_),
            ..
        }
    ));
    let null = json!({ "id": 2, "result": 1, "error": null });
    assert_eq!(
        read(&null),
        Line::Answer {
            id,
            outcome: Ok(json!(1))
        }
    );
    // As an agent answers a line it could not read.
    let lost = json!({ "id": null, "error": { "code": -32700, "message": "m" } });
    assert!(matches!(
        read(&lost),
        Line::Answer {
            id: None,
            outcome: Err(_)
        }
    ));
}

#[test]
fn text_is_cut_and_says_so_and_ids_never_are() {
    // The limit falls within the last character, which goes whole.
    let long = format!("{}é", "x".repeat(MAX_TEXT - 1));
    let Update::Reply(chunk) = update(json!({
        "sessionUpdate": "agent_message_chunk",
        "messageId": "m".repeat(MAX_ID + 1),
        "content": { "type": "text", "text": long },
    })) else {
        panic!("no reply");
    };
    assert_eq!(chunk.message, None);
    let Block::Text(kept) = chunk.block else {
        panic!("no text");
    };
    assert!(kept.cut);
    assert_eq!(kept.text.len(), MAX_TEXT - 1);

    let title = "t".repeat(MAX_FIELD + 1);
    let places = json!([{ "path": "p".repeat(MAX_PATH + 1) }, { "line": 1 }]);
    let call = call(json!({ "title": title, "locations": places }));
    assert!(call.title.unwrap().cut);
    let places = call.places.unwrap();
    assert!(places.read[0].path.cut);
    assert_eq!((places.read.len(), places.unread), (1, 1));

    let nameless = json!({ "sessionUpdate": "tool_call", "toolCallId": "c".repeat(MAX_ID + 1) });
    assert_eq!(update(nameless), Update::Other("tool_call".to_owned()));
}

#[test]
fn an_input_is_kept_whole_or_not_at_all() {
    let string = |len: usize| json!("x".repeat(len - 2));
    let input = |len| call(json!({ "rawInput": string(len) })).input;
    assert_eq!(input(MAX_RAW), Some(Raw::Whole(string(MAX_RAW))));
    assert_eq!(input(MAX_RAW + 1), Some(Raw::TooLong));
    assert_eq!(call(json!({ "rawInput": null })).input, None);
}

#[test]
fn lists_and_pictures_are_bounded() {
    let gave = vec![json!({ "type": "later" }); MAX_PIECES + 3];
    let gave = call(json!({ "content": gave })).gave.unwrap();
    assert_eq!((gave.read.len(), gave.unread), (MAX_PIECES, 3));
    // Replaced by nothing, which is not the same as unchanged.
    assert_eq!(
        call(json!({ "content": [] })).gave,
        Some(Default::default())
    );
    assert_eq!(call(json!({ "content": null })).gave, None);

    // A picture is bounded by its line first.
    const { assert!(MAX_PICTURE > MAX_LINE) };
}

#[test]
fn a_cost_is_a_number_that_can_be_shown() {
    let cost = |amount: Value| {
        let cost = json!({ "amount": amount, "currency": "USD" });
        let fields = json!({ "sessionUpdate": "usage_update", "used": 1, "size": 2, "cost": cost });
        match update(fields) {
            Update::Usage { cost, .. } => cost.map(|cost| cost.amount),
            other => panic!("no usage: {other:?}"),
        }
    };
    assert_eq!(cost(json!(0)), Some(0.0));
    assert_eq!(cost(json!(-1)), None);
    assert_eq!(cost(json!("1")), None);
}

#[test]
fn choices_in_groups_are_read_in_order() {
    let option = |value: &str| json!({ "value": value, "name": value });
    let result = json!({ "configOptions": [
        { "id": "a", "type": "select", "currentValue": "y", "options": [
            { "group": "g", "name": "G", "options": [option("x"), option("")] },
            option("y"),
        ] },
        { "id": "b", "type": "boolean", "currentValue": true },
        { "id": "c", "type": "later" },
        { "type": "select" },
    ] });
    let options = options::changed(&result).unwrap();
    assert_eq!(options.unread, 1);
    let Setting::Choice { choices, .. } = &options.read[0].setting else {
        panic!("no choice");
    };
    let values: Vec<_> = choices
        .read
        .iter()
        .map(|choice| choice.value.as_str())
        .collect();
    assert_eq!((values, choices.unread), (vec!["x", "y"], 1));
    assert_eq!(options.read[1].setting, Setting::Flag(true));
    assert_eq!(options.read[2].setting, Setting::Other("later".to_owned()));
}

#[test]
fn oso_writes_a_request_a_line() {
    let meta = json!({ "agent/extra": true });
    let first = wrote(&handshake::initialize(1, "0.0", Some(&meta)));
    assert_eq!(
        (&first["id"], &first["method"]),
        (&json!(1), &json!("initialize"))
    );
    let offered = &first["params"]["clientCapabilities"];
    assert_eq!(offered["_meta"], meta);
    // No file system and no terminal.
    let mut keys: Vec<_> = offered.as_object().unwrap().keys().collect();
    keys.sort();
    assert_eq!(keys, ["_meta", "elicitation", "session"]);

    for (open, method, session) in [
        (Open::New, "session/new", Value::Null),
        (Open::Load("s"), "session/load", json!("s")),
        (Open::Resume("s"), "session/resume", json!("s")),
    ] {
        let line = wrote(&handshake::open(2, open, "/work/a b"));
        assert_eq!(
            (&line["method"], &line["params"]["sessionId"]),
            (&json!(method), &session)
        );
        assert_eq!(line["params"]["cwd"], "/work/a b");
        assert_eq!(line["params"]["mcpServers"], json!([]));
    }

    let words = "two\nlines\r\u{2028}\u{0}\"";
    let sent = wrote(&prompt::prompt(3, "s", words));
    assert_eq!(
        sent["params"]["prompt"],
        json!([{ "type": "text", "text": words }])
    );
    let cancel = wrote(&prompt::cancel("s"));
    assert_eq!(
        (cancel.get("id"), &cancel["method"]),
        (None, &json!("session/cancel"))
    );
    let set = wrote(&options::set(4, "s", "mode", "plan"));
    let params = json!({ "sessionId": "s", "configId": "mode", "value": "plan" });
    assert_eq!(set["params"], params);
}
