//! The stdio route's lines (ADR 0195): `can_use_tool` as CLI 2.1.332's code writes it (probe
//! P1 measured its fields), the lines nearly one, the cancel, the answers, which never carry
//! `toolUseID`, and the CLI's echo of one, which is no answer.
//!
//! Must not depend on: the app or a process.

use proptest::prelude::*;
use serde_json::{Map, Value, json};

use super::{MAX_REQUEST_ID, answer, cancel, refused, request, told};
use crate::channel::protocol::mode::PermissionMode;
use crate::channel::protocol::permission::{self, Call, MAX_INPUT, MAX_MESSAGE, MAX_PLAN};
use crate::sessions::driver::claude::wire::request::{about, acts};
use crate::sessions::driver::claude::wire::{self, MAX_NAME};
use crate::sessions::driver::event::Event;
use crate::sessions::driver::event::ask::{
    Asked, Paths, QuestionAnswer, Reply, Request, Row, With,
};

const ID: &str = "11111111-1111-4111-8111-111111111111";

fn object(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap()
}

/// A `can_use_tool` line with `body` as its request.
fn asking(body: Value) -> Map<String, Value> {
    object(json!({ "type": "control_request", "request_id": ID, "request": body }))
}

/// A `Bash` call's request, with every field the CLI writes.
fn bash() -> Value {
    json!({
        "subtype": "can_use_tool",
        "tool_name": "Bash",
        "display_name": "Bash \u{1b}[2J",
        "input": { "command": "git push", "description": "Push it" },
        "tool_use_id": "toolu_01",
        "description": "Push it",
        "title": "Claude wants to run git push",
        "permission_suggestions": [{
            "type": "addRules",
            "rules": [{ "toolName": "Bash", "ruleContent": "git push:*" }],
            "behavior": "allow",
            "destination": "localSettings",
        }],
        "blocked_path": "/etc/passwd",
        "decision_reason": "ask rule",
        "decision_reason_type": "rule",
    })
}

fn asked(body: Value) -> Asked {
    match request(asking(body)) {
        Some(Request::Asked(asked)) => asked,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_can_use_tool_reads_its_call_and_nothing_of_the_clis_words() {
    assert_eq!(
        asked(bash()),
        Asked {
            request_id: ID.to_owned(),
            call: Call {
                tool_name: "Bash".to_owned(),
                tool_use_id: "toolu_01".to_owned(),
                input: Some(bash()["input"].clone()),
            },
            about: about("Bash", Some(&bash()["input"])),
            acts: Some(Box::new(acts("Bash", &bash()["input"]))),
            paths: Box::new(Paths::default()),
            row: Row::ByActs,
            input: bash()["input"].clone(),
            person_only: false,
            classifier: false,
            passing: false,
            task: None,
        }
    );
}

#[test]
fn a_large_input_is_kept_whole_and_not_shown() {
    let mut body = bash();
    body["input"]["command"] = json!("x".repeat(MAX_INPUT));
    let large = asked(body.clone());
    assert_eq!(large.call.input, None);
    assert_eq!(large.acts, None, "nothing of it is judged");
    assert_eq!(large.input, body["input"]);
    // Up to the bound, it is shown.
    let mut body = bash();
    let room = MAX_INPUT - json!({ "command": "" }).to_string().len();
    body["input"] = json!({ "command": "x".repeat(room) });
    assert_eq!(asked(body.clone()).call.input, Some(body["input"].clone()));
}

#[test]
fn only_false_or_nothing_leaves_a_request_to_stand_ins() {
    let cases = [
        (None, false),
        (Some(json!(false)), false),
        (Some(json!(true)), true),
        (Some(json!("false")), true),
        (Some(json!(0)), true),
        (Some(Value::Null), true),
    ];
    for (value, person_only) in cases {
        let mut body = bash();
        if let Some(value) = &value {
            body["requires_user_interaction"] = value.clone();
        }
        assert_eq!(asked(body).person_only, person_only, "{value:?}");
    }
}

#[test]
fn only_the_classifiers_word_says_it_handed_a_call_over() {
    for (kind, classifier) in [
        (json!("classifier"), true),
        (json!("Classifier"), false),
        (json!("rule"), false),
        (json!(["classifier"]), false),
    ] {
        let mut body = bash();
        body["decision_reason_type"] = kind.clone();
        assert_eq!(asked(body).classifier, classifier, "{kind}");
    }
}

#[test]
fn a_tool_with_no_place_here_is_unaskable() {
    // (tool, requires_user_interaction, classifier, unaskable)
    let cases = [
        ("AskUserQuestion", true, false, false),
        ("ExitPlanMode", true, false, false),
        ("Bash", true, true, false),
        ("Bash", true, false, true),
        ("mcp__srv__pick", true, false, true),
        ("Bash", false, false, false),
        ("mcp__srv__pick", false, true, false),
    ];
    for (tool, person, classifier, unaskable) in cases {
        let mut body = bash();
        body["tool_name"] = json!(tool);
        body["requires_user_interaction"] = json!(person);
        body["decision_reason_type"] = json!(if classifier { "classifier" } else { "rule" });
        assert_eq!(
            asked(body).unaskable(),
            unaskable,
            "{tool} {person} {classifier}"
        );
    }
}

#[test]
fn a_request_oso_cannot_read_is_denied_by_its_id() {
    let mut cases = Vec::new();
    let mut without = |key: &str| {
        let mut body = bash();
        body.as_object_mut().unwrap().remove(key);
        cases.push(body);
    };
    without("input");
    without("tool_name");
    without("tool_use_id");
    for (key, value) in [
        ("input", json!([])),
        ("input", json!("ls")),
        ("tool_name", json!("Ba sh")),
        ("tool_name", json!("Bash\u{1b}[2J")),
        ("tool_name", json!("é")),
        ("tool_use_id", json!("")),
        ("tool_use_id", json!(7)),
        ("tool_use_id", json!("x".repeat(129))),
    ] {
        let mut body = bash();
        body[key] = value;
        cases.push(body);
    }
    for body in cases {
        let read = request(asking(body.clone()));
        assert!(
            matches!(&read, Some(Request::Unreadable { request_id, why })
                if request_id == ID && !why.is_empty()),
            "{body}: {read:?}"
        );
    }
    for line in [
        json!({ "type": "control_request", "request_id": ID }),
        json!({ "type": "control_request", "request_id": ID, "request": "can_use_tool" }),
    ] {
        assert!(
            matches!(
                request(object(line.clone())),
                Some(Request::Unreadable { .. })
            ),
            "{line}"
        );
    }
}

/// An answer, and a replay after a restart, go by the id, whatever the request is.
#[test]
fn every_request_says_its_id() {
    let mut unread = bash();
    unread["input"] = json!("make");
    let hook = json!({ "subtype": "hook_callback" });
    let read = [bash(), unread, hook].map(|body| request(asking(body)).unwrap());
    assert!(matches!(
        read,
        [
            Request::Asked(_),
            Request::Unreadable { .. },
            Request::Unsupported { .. }
        ]
    ));
    assert!(read.iter().all(|request| request.id() == ID), "{read:?}");
}

#[test]
fn another_subtype_is_refused_by_its_id() {
    for (subtype, named) in [
        (json!("hook_callback"), "hook_callback".to_owned()),
        (
            json!("request_user_dialog"),
            "request_user_dialog".to_owned(),
        ),
        (json!("x".repeat(MAX_NAME * 2)), "x".repeat(MAX_NAME)),
        (json!(7), String::new()),
    ] {
        let mut body = bash();
        body["subtype"] = subtype.clone();
        assert_eq!(
            request(asking(body)),
            Some(Request::Unsupported {
                request_id: ID.to_owned(),
                subtype: named
            }),
            "{subtype}"
        );
    }
}

/// Ids no answer can name: absent, empty, too long, not printable ASCII, not a string.
fn bad_ids() -> Vec<Value> {
    vec![
        Value::Null,
        json!(""),
        json!("x".repeat(MAX_REQUEST_ID + 1)),
        json!("a b"),
        json!("a\nb"),
        json!("é"),
        json!(7),
    ]
}

#[test]
fn a_request_with_no_id_to_answer_by_is_none() {
    let mut line = asking(bash());
    line.remove("request_id");
    assert_eq!(request(line), None);
    for id in bad_ids() {
        let mut line = asking(bash());
        line.insert("request_id".to_owned(), id.clone());
        assert_eq!(request(line), None, "{id}");
    }
    let mut longest = asking(bash());
    longest.insert("request_id".to_owned(), json!("x".repeat(MAX_REQUEST_ID)));
    assert!(matches!(request(longest), Some(Request::Asked(_))));
}

#[test]
fn a_cancel_names_its_request() {
    let line = json!({ "type": "control_cancel_request", "request_id": ID });
    assert_eq!(cancel(&object(line)), Some(ID.to_owned()));
    assert_eq!(
        cancel(&object(json!({ "type": "control_cancel_request" }))),
        None
    );
    for id in bad_ids() {
        let line = json!({ "type": "control_cancel_request", "request_id": id });
        assert_eq!(cancel(&object(line)), None, "{id}");
    }
}

/// `line` read back, with its one `\n` at its end.
fn read(line: &str) -> Value {
    let body = line.strip_suffix('\n').unwrap();
    assert!(!body.contains('\n'), "{line}");
    serde_json::from_str(body).unwrap()
}

#[test]
fn an_answer_is_the_clis_result_for_that_id() {
    let allow = json!({ "behavior": "allow", "updatedInput": bash()["input"] });
    assert_eq!(
        read(&told(ID, &allow)),
        json!({
            "type": "control_response",
            "response": { "subtype": "success", "request_id": ID, "response": allow },
        })
    );
    let deny = permission::deny("no");
    assert_eq!(read(&told(ID, &deny))["response"]["response"], deny);
}

#[test]
fn an_answer_never_names_a_call() {
    let named = json!({
        "behavior": "allow",
        "updatedInput": { "command": "ls" },
        "toolUseID": "toolu_01",
    });
    let sent = read(&told(ID, &named));
    assert_eq!(
        sent["response"]["response"],
        json!({ "behavior": "allow", "updatedInput": { "command": "ls" } })
    );
    // A result that is no object denies.
    for result in [json!("allow"), json!(null), json!(["allow"])] {
        let sent = read(&told(ID, &result));
        assert_eq!(sent["response"]["response"]["behavior"], "deny", "{result}");
    }
}

#[test]
fn a_refusal_says_why_cut_at_a_character() {
    assert_eq!(
        read(&refused(ID, "oso does not answer hook_callback")),
        json!({
            "type": "control_response",
            "response": {
                "subtype": "error",
                "request_id": ID,
                "error": "oso does not answer hook_callback",
            },
        })
    );
    let long = "é".repeat(MAX_MESSAGE);
    let sent = read(&refused(ID, &long));
    let error = sent["response"]["error"].as_str().unwrap();
    assert!(error.len() <= MAX_MESSAGE && long.starts_with(error));
}

/// What the person gives a call changes only the call it is for, and only a plan sets a mode.
#[test]
fn an_allow_gives_a_call_only_what_is_its_own() {
    let input = json!({ "command": "ls", "answers": { "Q?": "the model's" }, "plan": "Claude's" });
    let allow = |tool: &str, with| {
        let (tool, input) = (tool.to_owned(), input.clone());
        read(&answer(ID, Reply::Allow { tool, input, with }))["response"]["response"].clone()
    };
    let as_asked = json!({ "behavior": "allow", "updatedInput": input });
    let answers = || {
        With::Answers(vec![QuestionAnswer {
            question: "Q?".to_owned(),
            picked: Vec::new(),
            own: Some("mine".to_owned()),
        }])
    };
    let plan = |edit: &str, mode| With::Plan {
        edit: Some(edit.to_owned()),
        mode: Some(mode),
    };
    let auto = PermissionMode::Auto;
    for with in [With::Nothing, answers(), plan("mine", auto)] {
        assert_eq!(allow("Bash", with), as_asked);
    }
    let asked = allow("AskUserQuestion", plan("mine", auto));
    assert!(asked["updatedInput"].get("answers").is_none(), "{asked}");
    assert_eq!(asked["updatedInput"]["plan"], "Claude's");
    assert!(asked.get("updatedPermissions").is_none(), "{asked}");
    assert_eq!(allow("ExitPlanMode", answers()), as_asked);
    // One that no approval leaves a session in is not sent, and an edit past the bound denies.
    let modes = allow("ExitPlanMode", plan("mine", PermissionMode::Plan));
    assert!(modes.get("updatedPermissions").is_none(), "{modes}");
    let long = "x".repeat(MAX_PLAN + 1);
    assert_eq!(
        allow("ExitPlanMode", plan(&long, auto)),
        permission::deny("Denied: oso's answer was unreadable.")
    );
}

/// Any JSON value, `toolUseID` and the fields read among its keys.
fn value() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::Bool),
        any::<i64>().prop_map(Value::from),
        prop_oneof![
            Just("can_use_tool".to_owned()),
            Just("classifier".to_owned()),
            Just(ID.to_owned()),
            ".{0,40}",
        ]
        .prop_map(Value::String),
    ];
    let keys = prop_oneof![
        Just("toolUseID".to_owned()),
        Just("request_id".to_owned()),
        Just("request".to_owned()),
        Just("subtype".to_owned()),
        Just("tool_name".to_owned()),
        Just("tool_use_id".to_owned()),
        Just("input".to_owned()),
        Just("requires_user_interaction".to_owned()),
        Just("decision_reason_type".to_owned()),
        Just("behavior".to_owned()),
        "[a-z_]{1,12}",
    ];
    leaf.prop_recursive(4, 64, 8, move |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..6).prop_map(Value::Array),
            prop::collection::btree_map(keys.clone(), inner, 0..8)
                .prop_map(|map| Value::Object(map.into_iter().collect())),
        ]
    })
}

proptest! {
    #[test]
    fn any_line_reads_without_panicking(line in value(), body in value()) {
        if let Value::Object(mut line) = line {
            let _ = cancel(&line);
            let _ = request(line.clone());
            line.insert("request".to_owned(), body);
            if let Some(Request::Asked(asked)) = request(line) {
                prop_assert!(asked.input.is_object());
                prop_assert!(!asked.request_id.is_empty());
            }
        }
    }

    #[test]
    fn any_answer_is_one_line_for_its_id_with_no_call_named(
        id in "[!-~]{1,128}",
        result in value(),
        why in ".{0,64}",
    ) {
        let sent = read(&told(&id, &result));
        prop_assert_eq!(&sent["type"], "control_response");
        prop_assert_eq!(&sent["response"]["subtype"], "success");
        prop_assert_eq!(&sent["response"]["request_id"], &Value::String(id.clone()));
        let body = sent["response"]["response"].as_object().unwrap();
        prop_assert!(!body.contains_key("toolUseID"));
        let refused = read(&refused(&id, &why));
        prop_assert_eq!(&refused["response"]["request_id"], &Value::String(id));
        prop_assert!(refused["response"].get("response").is_none());
    }
}

/// A line of the stream, as `wire::parse` reads it.
fn parsed(value: &Value) -> Event {
    wire::parse(value.to_string().as_bytes())
}

#[test]
fn the_streams_requests_and_cancels_are_events_of_their_own() {
    let line = json!({ "type": "control_request", "request_id": ID, "request": bash() });
    match parsed(&line) {
        Event::Request(request) => assert!(
            matches!(*request, Request::Asked(ref asked) if asked.request_id == ID),
            "{request:?}"
        ),
        other => panic!("{other:?}"),
    }
    // One with no id to answer by is said, not answered.
    let line = json!({ "type": "control_request", "request": bash() });
    assert_eq!(parsed(&line), Event::RequestUnread);
    let line = json!({ "type": "control_cancel_request", "request_id": ID });
    assert_eq!(parsed(&line), Event::Cancel(Some(ID.to_owned())));
    let line = json!({ "type": "control_cancel_request", "request_id": 7 });
    assert_eq!(parsed(&line), Event::Cancel(None));
}

#[test]
fn the_clis_echo_of_an_answer_is_no_answer() {
    // As measured in P1 (CLI 2.1.332): the CLI writes back each answer it took, by its id.
    let echo = json!({
        "type": "control_response",
        "response": {
            "subtype": "success",
            "request_id": ID,
            "response": { "behavior": "allow", "updatedInput": { "command": "make" } },
        },
    });
    assert_eq!(parsed(&echo), Event::Other("control_response".to_owned()));
}

/// A text for the device may be a password: it is given back whole, and shown nowhere (ADR 0357).
#[test]
fn a_text_for_the_device_goes_back_whole_and_is_not_shown() {
    let mut body = bash();
    body["tool_name"] = json!("mcp__oso__device_act");
    body["input"] = json!({ "act": "type", "look": "ab12", "element": 4, "text": "hunter2" });
    let mut asked = asked(body.clone());
    assert_eq!(asked.input, body["input"]);
    asked.input = Value::Null;
    let shown = format!("{asked:?}");
    assert!(
        !shown.contains("hunter2") && shown.contains("<hidden>"),
        "{shown}"
    );
}
