//! The questions of opencode's `question` tool: what of its form the person is asked, and what each
//! answer gives the form's fields (ADR 0341, step 8.3).
//!
//! Must not depend on: `app`, threads or a process; these tests drive the pure part only. The lines are
//! as opencode 2.6.7 wrote them (probe 8.0).

use super::*;
use crate::sessions::driver::acp::fields::MAX_FIELD;
use crate::sessions::driver::event::ask::{
    About, Asked, Choices, MAX_OPTIONS, MAX_QUESTIONS, Of, Part, QuestionAnswer, Shown, Unasked,
};

/// A question's two fields: `takes` in the first beside its texts, and the person's own words.
fn field(at: usize, title: &str, asked: &str, takes: Value) -> [(String, Value); 2] {
    let mut field = json!({ "title": title, "description": asked });
    let more = takes.as_object().unwrap().clone();
    field.as_object_mut().unwrap().extend(more);
    let own = json!({ "type": "string", "title": format!("{title} (other)"),
        "description": "Type your own answer" });
    [(format!("q{at}"), field), (format!("q{at}_custom"), own)]
}

fn options(labels: &[&str]) -> Value {
    let one = |label: &&str| json!({ "const": label, "title": label, "description": format!("about {label}") });
    labels.iter().map(one).collect()
}

fn one(labels: &[&str]) -> Value {
    json!({ "type": "string", "oneOf": options(labels) })
}

fn many(labels: &[&str]) -> Value {
    json!({ "type": "array", "items": { "anyOf": options(labels) } })
}

fn form(fields: impl IntoIterator<Item = (String, Value)>) -> Value {
    let properties: serde_json::Map<String, Value> = fields.into_iter().collect();
    json!({ "id": 4, "method": "elicitation/create", "params": {
        "mode": "form", "sessionId": ROOT, "toolCallId": "c", "message": "Questions",
        "requestedSchema": { "type": "object", "properties": properties, "required": [] },
    }})
}

/// A reader whose call `c` asks.
fn asking() -> Reader {
    let mut reader = reader();
    let named = json!({ "name": "question", "kind": "other", "rawInput": {} });
    give(&mut reader, &own(&call("c", "pending", &named)));
    let input = json!({ "rawInput": { "questions": [{ "question": "Which?" }] } });
    let gave = give(&mut reader, &own(&call("c", "in_progress", &input)));
    let Some(Event::Message(message)) = events(&gave).pop() else {
        panic!("{gave:?}");
    };
    let [Block::ToolUse { call, input }] = &message.blocks[..] else {
        panic!("{message:?}");
    };
    assert_eq!(call.kind, CallKind::Question);
    assert_eq!(input.question.as_deref(), Some("Which?"));
    reader
}

fn asked(gave: &Gave) -> Asked {
    match events(gave).pop() {
        Some(Event::Request(request)) => match *request {
            ask::Request::Asked(asked) => asked,
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

fn questions(form: &Value) -> Result<Vec<Choices>, Unasked> {
    let asked = asked(&give(&mut asking(), form));
    assert!(asked.person_only && !asked.unaskable());
    assert_eq!((&*asked.call.tool_use_id, &*asked.request_id), ("c", "4"));
    match asked.about {
        About::Questions(asked) => asked,
        other => panic!("{other:?}"),
    }
}

fn answer(question: &str, picked: &[&str], own: Option<&str>) -> QuestionAnswer {
    QuestionAnswer {
        question: question.to_owned(),
        picked: picked.iter().map(|&label| label.to_owned()).collect(),
        own: own.map(str::to_owned),
    }
}

#[test]
fn a_form_asks_its_questions_in_its_order() {
    let fields = (field(0, "Pick", "Which?", one(&["A, or so", "B"])).into_iter()).chain(field(
        1,
        "",
        "All?",
        many(&["C, D", "E"]),
    ));
    let about = |label: &str| (label.to_owned(), format!("about {label}"));
    let choices = |question: &str, header: &str, options, multi| Choices {
        question: question.to_owned(),
        header: header.to_owned(),
        options,
        multi,
        others: Vec::new(),
    };
    assert_eq!(
        questions(&form(fields)).unwrap(),
        [
            choices("Which?", "Pick", vec![about("A, or so"), about("B")], false),
            choices("All?", "", vec![about("C, D"), about("E")], true),
        ]
    );
    let mut said = form(field(0, "Pick", "Which?", one(&["A"])));
    said["params"]["message"] = json!("Read this first");
    let more = Part::Field("message".into(), Shown::Text("Read this first".into()));
    let asked = questions(&said).unwrap();
    assert_eq!(asked[0].others, [(Of::Request, more)], "never left out");
}

#[test]
fn a_form_that_the_float_cannot_show_says_why() {
    let plain = |takes| form(field(0, "Pick", "Which?", takes));
    let many_labels: Vec<String> = (0..=MAX_OPTIONS).map(|n| n.to_string()).collect();
    let many_labels: Vec<&str> = many_labels.iter().map(String::as_str).collect();
    let several = |count| (0..count).flat_map(|at| field(at, "", &format!("{at}?"), one(&["A"])));
    let twice = (0..2).flat_map(|at| field(at, "", "Which?", one(&["A"])));
    let long = "x".repeat(MAX_FIELD + 1);
    let titled = json!({ "type": "string", "oneOf": [{ "const": "a", "title": long }] });
    let mut needed = plain(one(&["A"]));
    needed["params"]["requestedSchema"]["required"] = json!(["q0"]);
    let mut bounded = many(&["A", "B"]);
    bounded["maxItems"] = json!(1);
    let cases = [
        (plain(one(&many_labels)), Unasked::Options(100)),
        (form(several(33)), Unasked::Questions(33)),
        (form(several(128)), Unasked::Questions(128)),
        // More fields than the driver reads.
        (form(several(129)), Unasked::Unread),
        (form(twice), Unasked::Alike),
        (plain(one(&["A", "A"])), Unasked::Alike),
        (plain(titled), Unasked::Long(MAX_FIELD)),
        // The value to send back, which is the label too, is read whole or not at all.
        (plain(one(&[&long])), Unasked::Unread),
        (plain(one(&[" "])), Unasked::Unread),
        (
            form(field(0, "", &long, one(&["A"]))),
            Unasked::Long(MAX_FIELD),
        ),
        (form(field(0, "Pick", " ", one(&["A"]))), Unasked::Unread),
        // Of another shape than the tool's.
        (form(None), Unasked::Unread),
        (needed, Unasked::Unread),
        (plain(bounded), Unasked::Unread),
        (plain(json!({ "type": "string" })), Unasked::Unread),
        (plain(json!({ "type": "number" })), Unasked::Unread),
        (form(field(1, "", "Which?", one(&["A"]))), Unasked::Unread),
        (
            form(field(0, "", "Which?", one(&["A"])).into_iter().take(1)),
            Unasked::Unread,
        ),
    ];
    for (form, why) in cases {
        assert_eq!(questions(&form), Err(why), "{form}");
        let mut reader = asking();
        give(&mut reader, &form);
        assert_eq!(reader.accept("4", &[answer("Which?", &["A"], None)]), None);
        assert!(reader.reject("4").unwrap().contains("decline"));
    }
}

/// As many as the float has room for, a text as long as one is read, and no option at all.
#[test]
fn a_form_at_its_bounds_is_asked_whole() {
    let labels: Vec<String> = (0..MAX_OPTIONS).map(|n| n.to_string()).collect();
    let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
    let fields = (0..MAX_QUESTIONS).flat_map(|at| field(at, "", &format!("{at}?"), one(&["A"])));
    assert_eq!(questions(&form(fields)).unwrap().len(), MAX_QUESTIONS);
    let long = "x".repeat(MAX_FIELD);
    let offers = json!({ "type": "string", "oneOf": [{ "const": "a", "title": long }] });
    let asked = questions(&form(field(0, "", &long, offers))).unwrap();
    assert_eq!((&asked[0].question, &asked[0].options[0].0), (&long, &long));
    let asked = questions(&form(field(0, "", "Which?", many(&labels)))).unwrap();
    assert_eq!(asked[0].options.len(), MAX_OPTIONS);

    for takes in [one(&[]), many(&[])] {
        let asks = form(field(0, "", "What name?", takes));
        assert_eq!(questions(&asks).unwrap()[0].options, []);
        let mut reader = asking();
        give(&mut reader, &asks);
        let line = reader.accept("4", &[answer("What name?", &[], Some("tidy"))]);
        let line: Value = serde_json::from_str(&line.unwrap()).unwrap();
        assert_eq!(line["result"]["content"], json!({ "q0_custom": "tidy" }));
    }
}

/// One whose fields cannot be read is open until it is declined, and one whose id cannot be sent back is
/// refused at once, as no answer would reach it.
#[test]
fn a_form_that_cannot_be_read_is_declined_and_not_refused() {
    let unread = form(field(0, "", "Which?", json!({ "type": "later" })));
    let mut reader = asking();
    let gave = give(&mut reader, &unread);
    assert_eq!(gave.reply, Vec::<String>::new());
    assert_eq!(questions(&unread), Err(Unasked::Unread));
    assert!(
        reader
            .reject("4")
            .unwrap()
            .contains(r#""action":"decline""#)
    );

    let mut unnamed = unread;
    unnamed["id"] = json!([4]);
    let mut reader = asking();
    let line: Value = serde_json::from_str(&give(&mut reader, &unnamed).reply[0]).unwrap();
    assert_eq!(
        (&line["id"], &line["error"]["code"]),
        (&Value::Null, &json!(-32600))
    );
}

#[test]
fn a_pick_and_own_words_go_in_fields_of_their_own() {
    let two =
        || {
            let fields = (field(0, "", "Which?", one(&["A, or so", "B"])).into_iter())
                .chain(field(1, "", "All?", many(&["C, D", "E"])));
            form(fields)
        };
    let picked = |one, all| [one, all];
    let cases = [
        (
            picked(
                answer("Which?", &["A, or so"], None),
                answer("All?", &["C, D", "E"], None),
            ),
            json!({ "q0": "A, or so", "q1": ["C, D", "E"] }),
        ),
        (
            picked(
                answer("Which?", &[], Some("mine, \"é\"\n")),
                answer("All?", &["E"], Some("F, G")),
            ),
            json!({ "q0_custom": "mine, \"é\"\n", "q1": ["E"], "q1_custom": "F, G" }),
        ),
        (
            picked(
                answer("Which?", &["B"], None),
                answer("All?", &[], Some("none")),
            ),
            json!({ "q0": "B", "q1_custom": "none" }),
        ),
    ];
    for (answers, content) in cases {
        let mut reader = asking();
        give(&mut reader, &two());
        let line = reader.accept("4", &answers).expect("an answer");
        let line: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(
            line["result"],
            json!({ "action": "accept", "content": content })
        );
        assert_eq!(reader.accept("4", &answers), None, "it goes once");
        assert_eq!(reader.reject("4"), None);
    }
    let not = [
        vec![answer("Which?", &["B"], None)],
        vec![answer("Which?", &["C"], None), answer("All?", &["E"], None)],
        vec![
            answer("Which?", &["B"], None),
            answer("Another?", &["E"], None),
        ],
        vec![answer("Which?", &["B"], None), answer("All?", &[], None)],
        vec![
            answer("Which?", &["A, or so", "B"], None),
            answer("All?", &["E"], None),
        ],
    ];
    for answers in not {
        let mut reader = asking();
        give(&mut reader, &two());
        assert_eq!(reader.accept("4", &answers), None, "{answers:?}");
        assert!(reader.reject("4").is_some(), "it is open still");
    }
}

/// What a choice sends may be another text than the one shown.
#[test]
fn a_pick_sends_its_value() {
    let shown = json!({ "type": "string", "oneOf": [{ "const": "a1", "title": "The first" }] });
    let mut reader = asking();
    give(&mut reader, &form(field(0, "", "Which?", shown)));
    let answers = [answer("Which?", &["The first"], None)];
    let line = reader.accept("4", &answers).unwrap();
    assert!(line.contains(r#""q0":"a1""#), "{line}");
}

/// Only the questions of a call that the session showed as asking are the person's to answer.
#[test]
fn a_form_of_another_call_or_session_is_never_asked() {
    let own_form = Told::Own(Own::Form("4".to_owned()));
    let asks = form(field(0, "", "Which?", one(&["A"])));
    let with = |key: &str, value: Value| {
        let mut form = asks.clone();
        form["params"][key] = value;
        form
    };
    for form in [
        with("sessionId", json!("ses_other")),
        with("sessionId", Value::Null),
        with("toolCallId", json!("d")),
        with("toolCallId", Value::Null),
    ] {
        let mut reader = asking();
        assert_eq!(
            give(&mut reader, &form).told,
            std::slice::from_ref(&own_form),
            "{form}"
        );
        assert_eq!(reader.accept("4", &[answer("Which?", &["A"], None)]), None);
    }
    let mut reader = reader();
    let shell = json!({ "name": "shell", "rawInput": { "command": "ls" } });
    give(&mut reader, &own(&call("c", "in_progress", &shell)));
    assert_eq!(give(&mut reader, &asks).told, [own_form]);
}
