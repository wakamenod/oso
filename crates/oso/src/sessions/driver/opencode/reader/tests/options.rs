//! What a session on opencode can be set to, and the line that sets it (ADR 0341, step 8.1), also after a host's
//! log was read again.
//!
//! Must not depend on: `app`, threads or a process; these tests drive the reader only.

use serde_json::{Value, json};

use super::again::{Log, open};
use super::{ROOT, events, give, own};
use crate::sessions::driver::event::Event;
use crate::sessions::driver::event::options::Of;
use crate::sessions::driver::opencode::reader::{Reader, Told};

fn select(id: &str, category: &str, now: &str, values: &[&str]) -> Value {
    let values: Vec<Value> = (values.iter())
        .map(|value| json!({ "value": value, "name": value }))
        .collect();
    json!({ "id": id, "name": id, "category": category, "type": "select",
        "currentValue": now, "options": values })
}

/// The options, as opencode 2.6.7 gives them, the model's id made unlike its category.
fn listed(model: &str, effort: Option<&str>) -> Value {
    let mut all = vec![select("the-model", "model", model, &["p/one", "p/two"])];
    all.extend(effort.map(|now| select("effort", "thought_level", now, &["high", "default"])));
    all.push(select("mode", "mode", "build", &["build", "plan"]));
    json!(all)
}

fn update(options: &Value) -> Value {
    own(&json!({ "sessionUpdate": "config_option_update", "configOptions": options }))
}

/// The number of the request `line`.
fn number(line: &str) -> u64 {
    serde_json::from_str::<Value>(line).unwrap()["id"]
        .as_u64()
        .unwrap()
}

/// The model and the effort in force, as each options event of `events` has them.
fn in_force(events: &[Event]) -> Vec<(String, Option<String>)> {
    let one = |event: &Event| match event {
        Event::Options(options) => Some((
            options.model.as_ref()?.now.clone()?,
            options
                .effort
                .as_ref()
                .and_then(|effort| effort.now.clone()),
        )),
        _ => None,
    };
    events.iter().filter_map(one).collect()
}

/// A session open, whose options are said.
fn said() -> (Reader, Log) {
    let (mut reader, mut log) = open();
    log.opencode(&mut reader, &update(&listed("p/one", Some("high"))));
    (reader, log)
}

#[test]
fn a_set_names_the_option_by_opencodes_id_and_a_listed_value() {
    let (mut reader, _) = said();
    assert_eq!(reader.set(Of::Model, "p/three"), None);
    let line: Value = serde_json::from_str(&reader.set(Of::Model, "p/two").unwrap()).unwrap();
    assert_eq!(line["method"], "session/set_config_option");
    let params = json!({ "sessionId": ROOT, "configId": "the-model", "value": "p/two" });
    assert_eq!(line["params"], params);
}

#[test]
fn an_agent_is_set_as_opencodes_mode() {
    let (mut reader, _) = said();
    assert_eq!(reader.set(Of::Agent, "auto"), None);
    let line: Value = serde_json::from_str(&reader.set(Of::Agent, "plan").unwrap()).unwrap();
    let params = json!({ "sessionId": ROOT, "configId": "mode", "value": "plan" });
    assert_eq!(line["params"], params);
}

/// The id and the values are of the same option.
#[test]
fn the_first_option_of_a_kind_is_the_one() {
    let (mut reader, _) = open();
    let two = json!([
        select("first", "model", "p/one", &["p/one", "p/two"]),
        select("second", "model", "q/one", &["q/one"]),
    ]);
    give(&mut reader, &update(&two));
    assert_eq!(reader.set(Of::Model, "q/one"), None);
    let line: Value = serde_json::from_str(&reader.set(Of::Model, "p/two").unwrap()).unwrap();
    assert_eq!(line["params"]["configId"], "first");
}

/// Also one at a time, and with a prompt waiting.
#[test]
fn a_set_waits_for_the_one_before_and_not_for_the_turn() {
    let (mut reader, _) = said();
    reader.message("hello").unwrap();
    let first = number(&reader.set(Of::Model, "p/two").unwrap());
    assert!(reader.setting());
    assert_eq!(reader.set(Of::Effort, "high"), None);
    let answer = json!({ "id": first, "result": { "configOptions": listed("p/two", None) } });
    let events = events(&give(&mut reader, &answer));
    assert_eq!(in_force(&events), [("p/two".to_owned(), None)]);
    assert_eq!(events.last(), Some(&Event::WasSet { refused: None }));
    assert!(!reader.setting() && reader.prompted());
    assert_eq!(reader.set(Of::Effort, "high"), None, "it has no levels now");
}

#[test]
fn a_refused_set_leaves_what_was() {
    let (mut reader, _) = said();
    let id = number(&reader.set(Of::Model, "p/two").unwrap());
    let error = json!({ "code": -32602, "message": "model not found" });
    let gave = events(&give(&mut reader, &json!({ "id": id, "error": error })));
    let refused = Some("model not found".to_owned());
    assert_eq!(gave, [Event::WasSet { refused }]);
    assert!(reader.set(Of::Model, "p/two").is_some());
}

#[test]
fn what_is_said_again_unchanged_gives_nothing() {
    let (mut reader, _) = said();
    let same = update(&listed("p/one", Some("high")));
    assert_eq!(events(&give(&mut reader, &same)), []);
    let commands = own(&json!({ "sessionUpdate": "available_commands_update",
        "availableCommands": [{ "name": "review", "description": "review changes" }] }));
    assert!(
        matches!(&events(&give(&mut reader, &commands))[..], [Event::Commands(c)] if c.len() == 1)
    );
    assert_eq!(events(&give(&mut reader, &commands)), []);
}

fn told_again(told: &[(u64, Told)]) -> Vec<Event> {
    let event = |(_, told): &(u64, Told)| match told {
        Told::Event(event) => Some(event.clone()),
        Told::Own(_) => None,
    };
    told.iter().filter_map(event).collect()
}

/// The next oso gets the answer to a set that waits, and never uses its number again.
#[test]
fn a_set_that_waits_is_waited_for_by_the_next_oso() {
    let (mut before, mut log) = said();
    let line = before.set(Of::Model, "p/two").unwrap();
    let id = number(&line);
    log.oso(line);
    let mut after = log.again().unwrap().reader;
    after.word(true);
    assert!(after.setting());
    assert!(number(&after.message("hello").unwrap()) > id);
    let answer = json!({ "id": id, "result": { "configOptions": listed("p/two", None) } });
    let events = events(&give(&mut after, &answer));
    assert_eq!(in_force(&events), [("p/two".to_owned(), None)]);
}

#[test]
fn an_answered_set_and_a_refused_one_are_as_they_were() {
    let (mut before, mut log) = said();
    for (value, answer) in [
        (
            "p/two",
            json!({ "result": { "configOptions": listed("p/two", Some("default")) } }),
        ),
        ("p/one", json!({ "error": { "code": 1, "message": "no" } })),
    ] {
        let line = before.set(Of::Model, value).unwrap();
        let mut answer = answer;
        answer["id"] = json!(number(&line));
        log.oso(line);
        log.opencode(&mut before, &answer);
    }
    let again = log.again().unwrap();
    let all = in_force(&told_again(&again.told));
    let last = ("p/two".to_owned(), Some("default".to_owned()));
    assert_eq!(all.last(), Some(&last));
    assert!(!again.reader.setting());
}
