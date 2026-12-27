//! ACP's fuzz target (ADR 0341, step 5): lines made at random, from the fixtures' lines cut or
//! with one value of theirs replaced, and from arbitrary bytes. Whatever they are, reading never
//! panics, what is kept is within its limits, every request of the agent's gets one line back
//! that is an answer to it, and no answer ever allows a call always.
//!
//! Must not depend on: `app`, threads or a process; these tests drive the pure part only.
//!
//! It runs in `just ci` with proptest's default cases. For a long run:
//! `PROPTEST_CASES=200000 cargo test -p oso --release sessions::driver::acp::fuzz_tests`.

use proptest::prelude::*;
use serde_json::{Value, json};

use super::ask::AnswerKind;
use super::form::{Given, Takes};
use super::tests::{PUBLISHED, RECORDED};
use super::*;
use crate::sessions::driver::opencode::lines;

fn fixtures() -> Vec<&'static str> {
    RECORDED.lines().chain(PUBLISHED.lines()).collect()
}

/// A value that a field might not expect.
fn odd() -> impl Strategy<Value = Value> {
    prop_oneof![
        Just(Value::Null),
        Just(json!(true)),
        Just(json!(-1)),
        Just(json!(u64::MAX)),
        Just(json!(1.5e300)),
        Just(json!([])),
        Just(json!([[], {}, null, "a", { "optionId": "once", "kind": "allow_always" }])),
        Just(json!({})),
        Just(json!({ "type": "text", "text": 1 })),
        Just(json!("")),
        Just(json!("once")),
        Just(json!("allow_once")),
        Just(json!("allow_always")),
        Just(json!("\u{0}\u{1b}[31m\u{202e}é\n")),
        Just(json!("é".repeat(MAX_NAME))),
        "[a-z/_]{0,12}".prop_map(Value::from),
    ]
}

/// How many values `value` holds, itself among them.
fn count(value: &Value) -> usize {
    1 + match value {
        Value::Array(items) => items.iter().map(count).sum(),
        Value::Object(fields) => fields.values().map(count).sum(),
        _ => 0,
    }
}

/// Puts `new` in place of the `at`th value of `value`, counted as [`count`] does.
fn replace(value: &mut Value, at: &mut usize, new: &Value) {
    if *at == 0 {
        *value = new.clone();
        *at = usize::MAX;
        return;
    }
    *at -= 1;
    let within: Vec<&mut Value> = match value {
        Value::Array(items) => items.iter_mut().collect(),
        Value::Object(fields) => fields.values_mut().collect(),
        _ => return,
    };
    for value in within {
        if *at == usize::MAX {
            return;
        }
        replace(value, at, new);
    }
}

/// A line: a fixture's, one cut short, one with a few values replaced, or bytes.
pub(crate) fn line() -> impl Strategy<Value = Vec<u8>> {
    let index = any::<prop::sample::Index>;
    let odds = prop::collection::vec((index(), odd()), 1..4);
    prop_oneof![
        1 => index().prop_map(|at| at.get(&fixtures()).as_bytes().to_vec()),
        1 => (index(), index()).prop_map(|(at, cut)| {
            let line = at.get(&fixtures()).as_bytes();
            line[..cut.index(line.len() + 1)].to_vec()
        }),
        6 => (index(), odds).prop_map(|(at, odds)| {
            let mut value: Value = serde_json::from_str(at.get(&fixtures())).expect("a fixture");
            for (at, new) in odds {
                let mut at = at.index(count(&value));
                replace(&mut value, &mut at, &new);
            }
            value.to_string().into_bytes()
        }),
        1 => prop::collection::vec(any::<u8>(), 0..200),
    ]
}

/// The one message that `line` is.
fn message(line: &str) -> Value {
    assert!(line.ends_with('\n') && line.matches('\n').count() == 1);
    serde_json::from_str(line).expect("oso writes JSON")
}

/// Something to give each field of a form.
fn given(takes: &Takes) -> Given {
    match takes {
        Takes::Text { .. } => Given::Text("a\nb".to_owned()),
        Takes::One(choices) => Given::Text(
            choices
                .first()
                .map_or_else(String::new, |choice| choice.value.clone()),
        ),
        Takes::Many { choices, .. } => {
            Given::Many(choices.iter().map(|choice| choice.value.clone()).collect())
        }
        Takes::Integer => Given::Integer(i64::MIN),
        Takes::Number => Given::Number(f64::INFINITY),
        Takes::Flag => Given::Flag(false),
    }
}

/// Every line oso could answer `line` with.
fn answers(line: &Line) -> Vec<String> {
    match line {
        Line::Ask(ask) => {
            let mut answers = vec![ask.reject(), ask.cancelled()];
            answers.extend(ask.allow());
            answers
        }
        Line::Form(form) => {
            let fields = form.fields.iter().flatten();
            let given: Vec<_> = fields
                .map(|field| (field.key.clone(), given(&field.takes)))
                .collect();
            vec![form.accept(&given), form.decline(), form.cancel()]
        }
        Line::Unserved { id, method, why } => vec![refuse(id, method, *why)],
        _ => Vec::new(),
    }
}

proptest! {
    #[test]
    fn any_bytes_read_without_panicking(bytes in prop::collection::vec(any::<u8>(), 0..4096)) {
        let _ = parse(&bytes);
    }

    #[test]
    fn any_line_is_read_and_every_request_can_be_answered(bytes in line()) {
        let line = parse(&bytes);
        let came: Option<Value> = serde_json::from_slice(&bytes).ok();
        let object = came.as_ref().is_some_and(Value::is_object);
        prop_assert_eq!(matches!(line, Line::Unreadable { .. }), !object);
        let came = came.unwrap_or_default();

        let answers = answers(&line);
        let asked = object && came.get("method").is_some() && came.get("id").is_some();
        prop_assert_eq!(asked, !answers.is_empty());
        // One whose id cannot be sent back is refused under `null`, and no other is.
        let named = came["id"].is_i64()
            || (came["id"].as_str()).is_some_and(|id| {
                (1..=MAX_ID).contains(&id.len()) && id.chars().all(|c| matches!(c, ' '..='~'))
            });
        let unnamed = matches!(line, Line::Unserved { why: Why::Id, .. });
        prop_assert_eq!(asked && !named, unnamed);
        let id = if named { &came["id"] } else { &Value::Null };
        for answer in &answers {
            let answer = message(answer);
            prop_assert_eq!(answer.get("id"), Some(id));
            prop_assert!(answer.get("method").is_none());
            prop_assert!(answer.get("result").is_some() != answer.get("error").is_some());
        }

        match &line {
            Line::Ask(ask) => {
                let options = came["params"]["options"].as_array().expect("its options");
                for answer in &answers {
                    let chosen = message(answer)["result"]["outcome"]["optionId"].clone();
                    let always = options.iter().any(|option| {
                        option["optionId"] == chosen && option["kind"] == "allow_always"
                    });
                    prop_assert!(chosen.is_null() || !always, "allows always");
                }
                let once = |answer: &ask::Answer| answer.kind == AnswerKind::AllowOnce;
                prop_assert!(ask.allow().is_none() || ask.answers.read.iter().any(once));
                let _ = lines::whose(ask.call.meta.as_ref());
            }
            Line::Form(form) => {
                let fields = came["params"]["requestedSchema"]["properties"].as_object();
                if let Some(read) = &form.fields {
                    prop_assert_eq!(read.len(), fields.map_or(0, Map::len));
                }
            }
            Line::Update(notice) => {
                let _ = notice.meta.as_ref().map(lines::retry);
            }
            Line::Other { method, params } => {
                prop_assert!(method.len() <= MAX_NAME);
                let _ = lines::child_update(params);
            }
            // Whatever oso asked, an agent may answer it with any of these.
            Line::Answer { outcome: Ok(result), .. } => {
                let agent = handshake::agent(result);
                let _ = agent.map(|agent| (lines::steers(&agent), lines::sends_children(&agent)));
                let _ = handshake::opened(result);
                let _ = options::changed(result);
                let _ = prompt::ended(result);
                let _ = lines::steered(result);
            }
            _ => {}
        }
    }

    #[test]
    fn whatever_the_person_writes_is_one_line(words in any::<String>()) {
        for line in [prompt::prompt(1, "s", &words), lines::steer(1, "s", &words)] {
            let sent = message(&line);
            prop_assert_eq!(&sent["params"]["prompt"][0]["text"], &json!(words));
        }
    }
}
