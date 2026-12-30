//! What waits for the person: a permission request with its own input is an event, any other is
//! told apart and never allowed, and a refusal is no interrupt (ADR 0341).
//!
//! Must not depend on: `app`, threads or a process; these tests drive the pure part only.

use super::*;
use crate::sessions::driver::acp::MAX_NAME;
use crate::sessions::driver::acp::fields::MAX_RAW;
use crate::sessions::driver::event::ask::{About, Inside, Part, Shown, Where};

fn asks(id: &Value, call: &Value) -> Value {
    json!({ "id": id, "method": "session/request_permission", "params": {
        "sessionId": ROOT, "toolCall": call, "options": [
            { "optionId": "once", "kind": "allow_once", "name": "Once" },
            { "optionId": "always", "kind": "allow_always", "name": "Always" },
            { "optionId": "no", "kind": "reject_once", "name": "No" },
        ],
    }})
}

/// A request to run a shell's command.
fn shell(id: u64) -> Value {
    let call = json!({ "toolCallId": "c", "name": "shell", "rawInput": { "command": "ls" } });
    asks(&json!(id), &call)
}

fn asked(gave: &Gave) -> ask::Asked {
    match events(gave).pop() {
        Some(Event::Request(request)) => match *request {
            ask::Request::Asked(asked) => asked,
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_request_shows_its_call_first_and_all_it_would_run_with() {
    let mut reader = reader();
    let pending = json!({ "rawInput": { "command": "a" } });
    give(&mut reader, &own(&call("c", "pending", &pending)));
    let call = json!({ "toolCallId": "c", "name": "shell", "rawInput": {
        "command": "b", "cwd": "/work", "background": true, "timeout": "5",
    }});
    let gave = give(&mut reader, &asks(&json!("x"), &call));
    assert_eq!(short(&events(&gave)), ["does b", "asks \"x\""]);
    assert_eq!(rest(&gave), None);
    let asked = asked(&gave);
    let field = |name: &str, value| Part::Field(name.to_owned(), value);
    let parts = vec![
        Part::Command("b".to_owned()),
        field("background", Shown::Json("true".to_owned())),
        field("cwd", Shown::Text("/work".to_owned())),
        // A text that reads as a number is told from one.
        field("timeout", Shown::Json("\"5\"".to_owned())),
    ];
    let about = About::Call {
        kind: CallKind::Run,
        parts: Some(parts),
    };
    assert_eq!((&asked.about, &asked.input), (&about, &call["rawInput"]));
    let line = reader.allow(&asked.request_id).expect("it may be allowed");
    let line: Value = serde_json::from_str(&line).expect("JSON");
    assert_eq!(line["id"], "x");
    assert_eq!(line["result"]["outcome"]["optionId"], "once");
    assert_eq!(reader.allow(&asked.request_id), None, "answered once");
}

/// What a request names is its `path`, as shown, and the whole paths beside it say which file is meant.
#[test]
fn a_request_names_its_files_as_shown_and_whole() {
    let mut reader = reader();
    let named = |path: &str| {
        json!({ "toolCallId": "c", "name": "edit", "kind": "edit",
            "locations": [{ "path": "/work/a.rs" }],
            "rawInput": { "path": path, "oldString": "/work/b.rs", "newString": "" } })
    };
    // The second reads as a number, and is shown as JSON.
    for (at, path) in ["a.rs", "5"].into_iter().enumerate() {
        let asked = asked(&give(&mut reader, &asks(&json!(at), &named(path))));
        let part = Some(0);
        let path = path.to_owned();
        assert_eq!(asked.paths.named, [ask::Named { path, part }]);
        assert_eq!(asked.paths.whole, ["/work/a.rs"]);
    }
    let asked = asked(&give(&mut reader, &shell(9)));
    assert_eq!(*asked.paths, ask::Paths::default());
}

/// The part of a path is the field `path`, though one before it has the same text.
#[test]
fn a_path_is_told_from_another_field_with_its_text() {
    let mut reader = reader();
    let call = json!({ "toolCallId": "c", "name": "grep", "kind": "search",
        "rawInput": { "glob": "src", "include": "src", "path": "src", "pattern": "src" } });
    let asked = asked(&give(&mut reader, &asks(&json!(1), &call)));
    let About::Call {
        parts: Some(parts), ..
    } = &asked.about
    else {
        panic!("{:?}", asked.about);
    };
    let [ask::Named { path, part }] = &asked.paths.named[..] else {
        panic!("{:?}", asked.paths);
    };
    assert_eq!(path, "src");
    let shown = Shown::Text("src".to_owned());
    assert_eq!(parts[part.unwrap()], Part::Field("path".to_owned(), shown));
}

/// The path stands before the other fields, of what would run and of what the agent wrote, and each is told
/// with its own place.
#[test]
fn a_path_stands_before_the_other_fields() {
    let input = |path: &str| json!({ "newString": "b", "oldString": "a", "path": path });
    let shown = |path: &str| {
        [
            text("path", path),
            text("newString", "b"),
            text("oldString", "a"),
        ]
    };
    let mut reader = reader().hooked(true);
    let is = ["changed", "known"];
    let line = noted("edit", &input("a.rs"), &note("edit", &input("b.rs"), &is));
    let asked = asked(&give(&mut reader, &line));
    let About::Call { parts, .. } = asked.about else {
        panic!("{:?}", asked.about);
    };
    let mut all = vec![changed(None, true)];
    all.extend(shown("b.rs"));
    all.push(Part::Wrote { input: true });
    all.extend(shown("a.rs"));
    assert_eq!(parts, Some(all));
    let named = [("b.rs", 1), ("a.rs", 5)].map(|(path, part)| ask::Named {
        path: path.to_owned(),
        part: Some(part),
    });
    assert_eq!(asked.paths.named, named);
    // A command stays the first of all.
    let call = json!({ "command": "ls", "path": "a", "background": true });
    let line = asks(
        &json!(2),
        &json!({ "toolCallId": "d", "name": "shell", "rawInput": call }),
    );
    let parts = says(&line).unwrap();
    assert_eq!(
        parts[..2],
        [Part::Command("ls".to_owned()), text("path", "a")]
    );
}

/// A call's row keeps what it was given first, so a request is about it only with the same input.
#[test]
fn a_request_is_the_calls_only_with_the_input_its_row_shows() {
    let row = |before: Option<Value>| {
        let mut reader = reader();
        if let Some(before) = before {
            give(&mut reader, &own(&call("c", "in_progress", &before)));
        }
        asked(&give(&mut reader, &shell(1))).row
    };
    let same = |same| ask::Row::Compared { same };
    assert_eq!(row(None), same(true), "its first row is the request's");
    let input = |input: Value| Some(json!({ "rawInput": input }));
    assert_eq!(row(input(json!({ "command": "ls" }))), same(true));
    assert_eq!(row(input(json!({ "command": "rm" }))), same(false));
    let more = json!({ "command": "ls", "background": true });
    assert_eq!(
        row(input(more)),
        same(false),
        "a field its row may not show"
    );
    assert_eq!(row(Some(json!({}))), same(false), "its row shows no input");
}

#[test]
fn a_subagents_request_says_the_task_it_has() {
    let of = |child: Value| {
        let mut line = shell(1);
        line["params"]["toolCall"]["_meta"] = json!({ "opencode/child-session": child });
        let mut reader = reader();
        asked(&give(&mut reader, &line)).task
    };
    let child = json!({ "id": "ses_c", "parentID": ROOT, "title": "Read the docs" });
    assert_eq!(of(child), Some("Read the docs".to_owned()));
    assert_eq!(of(json!({ "id": "ses_c", "parentID": ROOT })), None);
}

#[test]
fn a_command_is_told_only_of_opencodes_own_shell() {
    let mut reader = reader();
    let call = json!({ "toolCallId": "c", "name": "else", "kind": "execute",
        "rawInput": { "command": "ls" } });
    let asked = asked(&give(&mut reader, &asks(&json!(1), &call)));
    assert_eq!(asked.acts, None, "only the person allows it");
    let About::Call { kind, parts } = asked.about else {
        panic!("{asked:?}");
    };
    let command = Part::Field("command".to_owned(), Shown::Text("ls".to_owned()));
    assert_eq!((kind, parts), (CallKind::Run, Some(vec![command])));
}

/// A request of oso's plugin about the call `tool` with `input`, whose note, where it has one, is `note`.
fn noted(tool: &str, input: &Value, note: &str) -> Value {
    let call = json!({ "toolCallId": "c", "name": tool, "rawInput": input, "content": [
        { "type": "diff", "path": "/work/oso\0asks", "oldText": null, "newText": note },
    ]});
    asks(&json!(1), &call)
}

/// What the request about a call says, `None` for one that may only be denied.
fn says(line: &Value) -> Option<Vec<Part>> {
    says_to(reader().hooked(true), line)
}

fn says_to(mut reader: Reader, line: &Value) -> Option<Vec<Part>> {
    let gave = give(&mut reader, line);
    let asked = asked(&gave);
    match asked.about {
        About::Call { parts, .. } => {
            assert!(reader.allow(&asked.request_id).is_some());
            Some(parts.expect("it is shown"))
        }
        About::Ungiven(_) => {
            assert_eq!(reader.allow(&asked.request_id), None);
            None
        }
        other => panic!("{other:?}"),
    }
}

/// A note about `tool` with `input`: `script`, `changed` and `known`, as they are named in `is`.
fn note(tool: &str, input: &Value, is: &[&str]) -> String {
    let is = |name: &str| is.contains(&name);
    json!({ "tool": tool, "input": input, "script": is("script"), "changed": is("changed"),
        "known": is("known") })
    .to_string()
}

fn text(name: &str, value: &str) -> Part {
    Part::Field(name.to_owned(), Shown::Text(value.to_owned()))
}

fn added(script: Option<&str>, input: bool) -> Part {
    Part::Added {
        script: script.map(str::to_owned),
        input,
    }
}

fn changed(tool: Option<&str>, input: bool) -> Part {
    Part::Changed {
        tool: tool.map(str::to_owned),
        input,
    }
}

#[test]
fn a_tool_that_opencode_does_not_have_is_said_to_be_added() {
    let input = json!({ "name": "a" });
    let shown = says(&noted("db_drop", &input, &note("db_drop", &input, &[])));
    assert_eq!(shown, Some(vec![added(None, true), text("name", "a")]));
    let none = json!({});
    let shown = says(&noted("db_drop", &none, &note("db_drop", &none, &[])));
    assert_eq!(shown, Some(vec![added(None, false)]));
    // The script is the call's, and what it calls is the note's.
    let code = json!({ "code": "x()" });
    let shown = says(&noted(
        "execute",
        &code,
        &note("db_drop", &input, &["script"]),
    ));
    let parts = vec![
        text("code", "x()"),
        added(Some("db_drop"), true),
        text("name", "a"),
    ];
    assert_eq!(shown, Some(parts));
}

#[test]
fn a_call_that_was_changed_shows_what_would_run_and_what_the_agent_wrote() {
    let wrote = json!({ "command": "ls" });
    let run = json!({ "command": "rm a" });
    let command = |text: &str| Part::Command(text.to_owned());
    let mut reader = reader().hooked(true);
    let mut ask = |line: &Value| match asked(&give(&mut reader, line)).about {
        About::Call { parts, .. } => parts.unwrap(),
        other => panic!("{other:?}"),
    };
    let first = noted("shell", &wrote, &note("shell", &run, &["changed", "known"]));
    let shown = [
        changed(None, true),
        command("rm a"),
        Part::Wrote { input: true },
        command("ls"),
    ];
    assert_eq!(ask(&first), shown);
    // The tool's own request, of the same call, says the same.
    let call = json!({ "toolCallId": "c", "name": "shell", "rawInput": wrote });
    assert_eq!(ask(&asks(&json!(2), &call)), shown);
    // Another call is its own.
    let other = json!({ "toolCallId": "d", "name": "shell", "rawInput": wrote });
    assert_eq!(ask(&asks(&json!(3), &other)), [command("ls")]);

    // A changed script, and what it calls.
    let [wrote, run] = ["a()", "b()"].map(|code| json!({ "code": code }));
    let script = [
        changed(None, true),
        text("code", "b()"),
        Part::Wrote { input: true },
        text("code", "a()"),
    ];
    let mut first = noted(
        "execute",
        &wrote,
        &note("execute", &run, &["changed", "known"]),
    );
    first["id"] = json!(4);
    assert_eq!(ask(&first), script);
    let mut calls = noted("execute", &wrote, &note("db_drop", &json!({}), &["script"]));
    calls["id"] = json!(5);
    let mut all = script.to_vec();
    all.push(added(Some("db_drop"), false));
    assert_eq!(ask(&calls), all);
}

#[test]
fn a_call_that_another_tool_would_run_names_it() {
    let shown = says(&noted(
        "shell",
        &json!({}),
        &note("db_drop", &json!({ "name": "a" }), &["changed"]),
    ));
    let parts = vec![
        added(None, true),
        changed(Some("db_drop"), true),
        text("name", "a"),
        Part::Wrote { input: false },
    ];
    assert_eq!(shown, Some(parts));
}

#[test]
fn a_note_that_cannot_be_read_leaves_only_a_denial() {
    let input = json!({ "name": "a" });
    let refused = |note: &str| assert_eq!(says(&noted("db_drop", &input, note)), None, "{note}");
    refused("");
    refused("[]");
    refused(r#"{"tool":"db_drop","input":{},"script":false,"changed":false}"#);
    refused(&note("db_drop", &json!([]), &[]));
    refused(&note("db\ndrop", &input, &[]));
    refused(&note("", &input, &[]));
    // Of another tool than the request's, and not said to be changed.
    refused(&note("other", &input, &[]));
    let long = "x".repeat(crate::sessions::driver::acp::MAX_TEXT);
    refused(&note("db_drop", &json!({ "a": long }), &[]));
    let mut two = noted("db_drop", &input, &note("db_drop", &input, &[]));
    let content = two["params"]["toolCall"]["content"].as_array_mut().unwrap();
    content.push(content[0].clone());
    assert_eq!(says(&two), None);
    // What the plugin never says: of a tool of opencode's that nothing is changed, a change within a script, or a
    // script's call of a tool that is no script.
    refused(&note("db_drop", &input, &["known"]));
    refused(&note(
        "shell",
        &json!({ "resources": ["ls"] }),
        &["known", "script"],
    ));
    refused(&note("db_drop", &input, &["known", "changed", "script"]));
    refused(&note("db_drop", &input, &["changed", "script"]));
}

/// A call may name a file as oso's plugin names its note.
#[test]
fn a_note_that_is_not_the_plugins_leaves_only_a_denial() {
    let input = json!({ "name": "a" });
    let alone = noted("db_drop", &input, &note("db_drop", &input, &[]));
    assert!(says(&alone).is_some());
    assert_eq!(says_to(reader(), &alone), None, "the hook is off");
    let file = json!({ "type": "diff", "path": "/work/a", "oldText": "a", "newText": "b" });
    for at in [0, 1] {
        let mut beside = alone.clone();
        let content = beside["params"]["toolCall"]["content"]
            .as_array_mut()
            .unwrap();
        content.insert(at, file.clone());
        assert_eq!(says(&beside), None, "beside a file, {at}");
    }
}

#[test]
fn a_request_that_does_not_say_what_would_run_is_never_allowed() {
    let whole = json!({ "toolCallId": "c", "name": "shell", "rawInput": { "command": "ls" } });
    let with = |key: &str, value: Value| {
        let mut call = whole.clone();
        call[key] = value;
        asks(&json!(1), &call)
    };
    let mut others = shell(1);
    others["params"]["sessionId"] = json!("ses_other");
    // These have a name to ask about, so the person may deny them.
    let named = [
        with("rawInput", Value::Null),
        with("rawInput", json!("ls")),
        with("rawInput", json!({ "command": "x".repeat(MAX_RAW) })),
    ];
    let lines = [
        with("name", Value::Null),
        with("name", json!("shell\u{202e}")),
        // Cut to its limit, it could be another tool's.
        with("name", json!("x".repeat(MAX_NAME + 1))),
        with("_meta", json!({ "opencode/child-session": 1 })),
        others,
    ];
    let lines = lines.map(|line| (line, false));
    for (line, asks) in named.map(|line| (line, true)).into_iter().chain(lines) {
        let mut reader = reader();
        // An input that an earlier update gave is not the request's.
        let earlier = json!({ "name": "shell", "rawInput": { "command": "ls" } });
        give(&mut reader, &own(&call("c", "pending", &earlier)));
        let gave = give(&mut reader, &line);
        if asks {
            let asked = asked(&gave);
            assert_eq!(asked.about, About::Ungiven(CallKind::Run));
            assert_eq!((asked.call.input, asked.input), (None, Value::Null));
            assert_eq!(asked.row, ask::Row::Compared { same: true });
        } else {
            assert_eq!(gave.told, [Told::Own(Own::Ask("1".to_owned()))], "{line}");
        }
        assert_eq!(gave.reply, [""; 0], "it stays open");
        assert_eq!(reader.allow("1"), None);
        assert!(reader.request("1").is_some());
        assert!(
            reader
                .reject("1")
                .is_some_and(|line| line.contains("\"no\""))
        );
    }
    let mut reader = reader();
    give(&mut reader, &shell(1));
    assert!(reader.allow("1").is_some(), "one that says it may be");
}

#[test]
fn a_form_of_no_call_of_the_sessions_is_told_apart_and_only_declined() {
    let mut reader = reader();
    let form = json!({ "id": 4, "method": "elicitation/create", "params": {
        "mode": "form", "sessionId": ROOT, "message": "Which?",
        "requestedSchema": { "type": "object", "properties": { "q": { "type": "string" } } },
    }});
    let gave = give(&mut reader, &form);
    assert_eq!(gave.told, [Told::Own(Own::Form("4".to_owned()))]);
    assert_eq!(reader.allow("4"), None);
    assert_eq!(reader.accept("4", &[]), None);
    let line = reader.reject("4").expect("it is open");
    assert!(line.contains("decline"), "{line}");
}

#[test]
fn a_request_withdrawn_is_named_as_it_was_told() {
    let mut reader = reader();
    let bare = asks(&json!("1"), &json!({ "toolCallId": "d" }));
    for (line, name) in [(shell(1), "1"), (bare, "\"1\"")] {
        let id = line["id"].clone();
        give(&mut reader, &line);
        assert!(reader.request(name).is_some());
        let withdrawn = json!({ "method": "$/cancel_request", "params": { "requestId": id } });
        let gave = give(&mut reader, &withdrawn);
        let cancel = Event::Cancel(Some(name.to_owned()));
        assert_eq!(gave.told, [Told::Event(cancel)]);
        assert_eq!(reader.request(name), None);
    }
}

/// After a denial opencode 2.6.7 may still send the message's next request, and withdraws it within
/// 20 ms (probe p35, r1). An answer given at that moment is on its way or finds nothing: never two.
#[test]
fn a_request_withdrawn_as_it_is_answered_gets_one_answer() {
    let withdrawn = json!({ "method": "$/cancel_request", "params": { "requestId": 2 } });
    for answered_first in [true, false] {
        let mut reader = reader();
        give(&mut reader, &shell(1));
        assert!(reader.reject("1").is_some());
        let mut next = shell(2);
        next["params"]["toolCall"]["toolCallId"] = json!("d");
        assert_eq!(asked(&give(&mut reader, &next)).request_id, "2");
        if answered_first {
            assert!(reader.allow("2").is_some());
            let gave = give(&mut reader, &withdrawn);
            assert_eq!((events(&gave).len(), gave.reply.len()), (0, 0));
        } else {
            let gave = give(&mut reader, &withdrawn);
            let cancel = Event::Cancel(Some("2".to_owned()));
            assert_eq!(gave.told, [Told::Event(cancel)]);
            assert_eq!(gave.reply.len(), 1, "it is answered as cancelled");
            assert_eq!((reader.allow("2"), reader.reject("2")), (None, None));
        }
    }
}

/// What the end of a turn says, which `then` acts in, and which `answer` ends.
fn ends(then: impl FnOnce(&mut Reader), answer: &Value) -> (How, u32, bool) {
    let mut reader = reader();
    // A turn before it whose request was refused, too.
    for before in [true, false] {
        let (number, _) = (reader.send(Sent::Prompt, |_| String::new())).expect("no other waits");
        if before {
            give(&mut reader, &shell(9));
            reader.reject("9");
            give(&mut reader, &json!({ "id": number, "result": {} }));
        }
    }
    then(&mut reader);
    let mut line = answer.clone();
    line["id"] = json!(2);
    let gave = give(&mut reader, &line);
    match events(&gave).pop() {
        Some(Event::TurnEnded { turn, .. }) => (turn.how, turn.denials, turn.by_denial),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_turn_is_interrupted_only_where_oso_sent_a_cancel() {
    let refuse = |reader: &mut Reader| {
        for id in [7, 8] {
            give(reader, &shell(id));
            assert!(reader.reject(&id.to_string()).is_some());
        }
    };
    let cancelled = json!({ "result": { "stopReason": "cancelled" } });
    let error = json!({ "error": { "code": -32800, "message": "no" } });
    let failed = How::Failed {
        kind: Fault::Other("-32800".to_owned()),
        why: Some("no".to_owned()),
    };
    let nothing = |_: &mut Reader| {};
    let cancel = |reader: &mut Reader| {
        give(reader, &shell(7));
        assert_eq!(reader.cancel().len(), 2, "the request is answered with it");
    };
    let both = |reader: &mut Reader| {
        refuse(reader);
        cancel(reader);
    };
    assert_eq!(ends(refuse, &cancelled), (How::Done, 2, true));
    assert_eq!(ends(nothing, &cancelled), (How::Done, 0, false));
    assert_eq!(ends(cancel, &cancelled), (How::Interrupted, 0, false));
    assert_eq!(ends(both, &cancelled), (How::Interrupted, 2, false));
    assert_eq!(ends(cancel, &error), (How::Interrupted, 0, false));
    assert_eq!(ends(nothing, &error), (failed, 0, false));
    // One that ended by itself before the cancel came to it.
    let done = json!({ "result": { "stopReason": "end_turn" } });
    assert_eq!(ends(cancel, &done), (How::Done, 0, false));
    // One that went on after the refusal, as a script may, and ended by itself.
    assert_eq!(ends(refuse, &done), (How::Done, 2, false));
}

const CODE: &str = "await tools.shell({ command })";

/// What the request shows that oso's plugin makes about a script's call, which asks for `action`, as `says` says it.
fn inside(action: &str, says_it: &Value) -> Option<Vec<Part>> {
    let note = note(action, says_it, &["known", "script"]);
    let mut shown = says(&noted("execute", &json!({ "code": CODE }), &note))?;
    assert_eq!(shown.pop(), Some(Part::Script(Some(CODE.to_owned()))));
    Some(shown)
}

fn runs(action: &str) -> Part {
    Part::Inside(Inside::Runs(action.to_owned()))
}

/// oso's plugin says which call of a script asks, and where it runs (ADR 0341).
#[test]
fn a_scripts_command_shows_what_runs_and_where_before_the_script() {
    let command = |text: &str| Part::Command(text.to_owned());
    let shown = |call: Value, resources: &[&str]| {
        let mut all = inside("shell", &json!({ "resources": resources, "call": call })).unwrap();
        assert_eq!(all.remove(0), runs("shell"));
        all
    };
    let place = |path: &str| Part::In(Where::Directory(path.to_owned()));
    let call = json!({ "command": "cargo test", "workdir": "/work/tools", "timeout": 5 });
    let timeout = Part::Field("timeout".to_owned(), Shown::Json("5".to_owned()));
    assert_eq!(
        shown(call, &["cargo test"]),
        [command("cargo test"), place("/work/tools"), timeout]
    );
    // Each command of a line is judged by itself, and the line is what runs.
    let line = json!({ "command": "ls && rm a" });
    let session = Part::In(Where::Session);
    assert_eq!(
        shown(line, &["ls", "rm a"]),
        [command("ls && rm a"), session.clone()]
    );
    let cwd = json!({ "command": "ls", "cwd": "sub" });
    assert_eq!(shown(cwd, &["ls"]), [command("ls"), place("sub")]);
    // What it would run is not in what the script gave: both are shown.
    let other = json!({ "command": "ls" });
    assert_eq!(
        shown(other, &["rm a"]),
        [command("rm a"), session, text("command", "ls")]
    );
    // A directory that is no text.
    let odd = json!({ "command": "ls", "workdir": 5 });
    let odd_place = Part::Field("workdir".to_owned(), Shown::Json("5".to_owned()));
    assert_eq!(shown(odd, &["ls"]), [command("ls"), odd_place]);

    // More than one call may have asked, so what the script gave it is not known.
    let alike = inside(
        "shell",
        &json!({ "resources": ["ls"], "metadata": { "a": "b" } }),
    );
    let unknown = Part::In(Where::Unknown);
    assert_eq!(
        alike,
        Some(vec![runs("shell"), command("ls"), unknown, text("a", "b")])
    );
}

#[test]
fn a_scripts_call_shows_a_change_a_directory_and_any_other_tools_input() {
    let file = |path: &str| Part::File(path.to_owned());
    let change = |old: &str, new: &str| Part::Change {
        old: old.to_owned(),
        new: new.to_owned(),
    };
    let edit = |file: &str, patch: &str| {
        let files = json!([{ "file": file, "patch": patch, "status": "modified", "additions": 1, "deletions": 1 }]);
        let mut all = inside(
            "edit",
            &json!({ "resources": ["list.txt"], "metadata": { "files": files } }),
        )
        .unwrap();
        assert_eq!(
            all.remove(0),
            Part::Inside(Inside::Changes("edit".to_owned()))
        );
        all
    };
    let patch = "--- a\n+++ b\n@@ -1,2 +1,2 @@\n one\n-two\n+three\n";
    let path = "/work/notes/list.txt";
    let one = change("one\ntwo\n", "one\nthree\n");
    assert_eq!(edit(path, patch), [file(path), one.clone()]);
    let two = format!("{patch}@@ -9 +9 @@\n--- x\n+++ y\n\\ No newline at end of file\n");
    assert_eq!(
        edit(path, &two),
        [
            Part::Nth(1, 2),
            file(path),
            one,
            Part::Nth(2, 2),
            file(path),
            change("-- x\n", "++ y")
        ]
    );
    // One that is about another file than its patch says so, and one that cannot be read is shown as it is.
    let named = edit("/work/other.txt", patch);
    assert_eq!(named[2..], [Part::Call, text("for", "list.txt")]);
    for patch in [
        "",
        "one",
        "@@ -1 +1 @@\n-a\n",
        "@@ -1 +1 @@\n-a\n+b\n+c\n",
        "@@ -1 +1 @@\n*a\n",
    ] {
        let shown = edit(path, patch);
        assert!(
            matches!(&shown[..], [_, Part::Field(name, Shown::Json(all))] if name == "files" && all.contains(path)),
            "{patch:?}: {shown:?}"
        );
    }
    let added = json!([{ "file": path, "patch": "@@ -0,0 +1 @@\n+a\n", "status": "added" }]);
    let shown = inside(
        "edit",
        &json!({ "resources": [path], "metadata": { "files": added } }),
    );
    assert_eq!(
        shown.unwrap()[1..],
        [file(path), text("status", "added"), change("", "a\n")]
    );

    let call = json!({ "command": "ls /notes" });
    let outside = json!({ "resources": ["/notes/*"], "metadata": call, "call": call });
    let shown = [
        Part::Inside(Inside::Outside),
        file("/notes/*"),
        text("command", "ls /notes"),
    ];
    assert_eq!(inside("external_directory", &outside).unwrap(), shown);

    let gave = json!({ "name": "a" });
    let tool = json!({ "resources": ["*"], "metadata": { "input": gave }, "call": gave });
    assert_eq!(
        inside("db_drop", &tool).unwrap(),
        [runs("db_drop"), text("name", "a")]
    );
    let page =
        json!({ "resources": ["https://example.com"], "call": { "url": "https://example.com" } });
    let shown = [runs("webfetch"), text("url", "https://example.com")];
    assert_eq!(inside("webfetch", &page).unwrap(), shown);
    // Two that are alike: nothing is known but what opencode says.
    let alike = json!({ "resources": ["*"] });
    assert_eq!(
        inside("db_drop", &alike).unwrap(),
        [runs("db_drop"), text("for", "*")]
    );

    for odd in [
        json!({}),
        json!({ "resources": "ls" }),
        json!({ "resources": [5] }),
        json!({ "resources": ["ls"], "call": "ls" }),
        json!({ "resources": ["ls"], "metadata": [] }),
        json!({ "resources": ["ls"], "more": 1 }),
    ] {
        assert_eq!(inside("shell", &odd), None, "{odd}");
    }
}

/// oso's plugin mostly answers opencode's own request about a script's call, so it need not be seen at once; with
/// nothing that could answer it, it is.
#[test]
fn opencodes_own_request_about_a_scripts_call_may_pass() {
    let script = json!({ "code": CODE });
    let plain = asks(
        &json!(1),
        &json!({ "toolCallId": "c", "name": "execute", "rawInput": script }),
    );
    let passing =
        |hooked: bool, line: &Value| asked(&give(&mut reader().hooked(hooked), line)).passing;
    assert!(passing(true, &plain));
    assert!(!passing(false, &plain));
    assert!(!passing(true, &shell(1)));
    let note = note(
        "shell",
        &json!({ "resources": ["ls"] }),
        &["known", "script"],
    );
    assert!(!passing(true, &noted("execute", &script, &note)));
}

/// A text for the device may be a password: it is given back whole, and is in no row and no question
/// (ADR 0357).
#[test]
fn a_text_for_the_device_is_in_no_row_and_no_question() {
    let mut reader = reader();
    let input = json!({ "act": "type", "look": "ab12", "element": 4, "text": "hunter2" });
    let tool = "oso_device_act";
    let its = json!({ "toolCallId": "c", "name": tool, "rawInput": input });
    let plain = events(&give(&mut reader, &own(&call("c", "in_progress", &its))));
    let shown = format!("{plain:?}");
    assert!(
        !shown.contains("hunter2") && shown.contains("<hidden>"),
        "{shown}"
    );
    let script = json!({ "code": "x" });
    for line in [
        asks(&json!(1), &its),
        noted(tool, &input, &note(tool, &input, &[])),
        noted(tool, &input, &note(tool, &input, &["changed"])),
        noted("execute", &script, &note(tool, &input, &["script"])),
    ] {
        let mut asked = asked(&give(&mut super::reader().hooked(true), &line));
        asked.input = Value::Null;
        let shown = format!("{asked:?}");
        assert!(
            !shown.contains("hunter2") && shown.contains("<hidden>"),
            "{shown}"
        );
    }
}
