//! A carried native session's entry, written and read back checked (ADR 0281, section 2).
//!
//! Must not depend on: `app` or a process; the entries are values.

use std::time::{Duration, SystemTime};

use serde_json::{Value, json};

use super::super::natives::NativeResume;
use super::super::terminals::CarriedBridge;
use super::{
    CarriedAsk, CarriedSteer, MAX_ASKS, MAX_NATIVE_CARRIED, MAX_SENT, MAX_SENT_TEXT, NativeCarried,
    Turn, entry,
};
use crate::channel::protocol::mode::PermissionMode;

const SESSION: &str = "0123abcd-0123-4567-89ab-0123456789ab";

fn at(micros: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_micros(micros)
}

/// A session whose items are numbered from `first`: init, control, todo, an ask, a text sent
/// and its rest, six in all.
fn carried(id: &str, first: usize) -> NativeCarried {
    NativeCarried {
        resume: NativeResume {
            id: id.to_owned(),
            mode: Some(PermissionMode::Plan),
            model: Some("model".into()),
            effort: None,
            remote: None,
            driver: None,
        },
        process: CarriedBridge {
            pid: 4300,
            started: at(1_700_000_000_123_456),
        },
        bridge: Some(CarriedBridge {
            pid: 4301,
            started: at(1_700_000_001_000_000),
        }),
        turn: Turn {
            running: true,
            ran_ms: Some(1500),
            compacting: false,
        },
        init: Some(first),
        control: Some(first + 1),
        todo: Some(first + 2),
        next_request: 9,
        asks: vec![CarriedAsk {
            request_id: "q1".into(),
            item: first + 3,
        }],
        sent: vec![first + 4],
        steers: vec![CarriedSteer {
            sent: 0,
            id: "s1".into(),
            next: true,
        }],
        background: 2,
        rest: Some(first + 5),
    }
}

/// A state with `entries`, and `items` of `len` bytes each, after an empty editor's.
fn state(entries: Vec<Value>, items: usize, len: usize) -> Value {
    let editor = oso_core::editor::Editor::default();
    let (mut state, _) =
        super::super::export(&editor, &[], None, &[], 1, None, &[], None, &[]).unwrap();
    let list = state["items"].as_array_mut().unwrap();
    assert!(list.is_empty(), "an empty editor carries no item");
    list.extend((0..items).map(|_| json!(len)));
    super::add(&mut state, entries);
    state
}

fn read(state: &Value) -> Result<Vec<NativeCarried>, String> {
    super::super::parse(state).map(|state| state.native_carried)
}

#[test]
fn a_carried_session_reads_back_as_it_was_written() {
    let written = carried(SESSION, 0);
    let state = state(vec![entry(&written).unwrap()], 6, 10);
    assert_eq!(read(&state).unwrap(), vec![written]);
}

#[test]
fn a_state_without_the_field_carries_none() {
    assert_eq!(read(&state(Vec::new(), 0, 0)).unwrap(), Vec::new());
}

#[test]
fn an_entry_whose_values_do_not_read_is_left_out() {
    let mut bad = entry(&carried(SESSION, 0)).unwrap();
    bad["process"]["pid"] = json!(1);
    let other = "4567abcd-0123-4567-89ab-0123456789ab";
    let good = entry(&carried(other, 6)).unwrap();
    let read = read(&state(vec![bad.clone(), good], 12, 10)).unwrap();
    assert_eq!(read.len(), 1);
    assert_eq!(read[0].resume.id, other);
    for (key, value) in [
        ("id", json!("not an id")),
        ("mode", json!("bypassAll")),
        ("next_request", json!(-1)),
        ("turn", json!({ "running": "yes" })),
    ] {
        let mut bad = entry(&carried(SESSION, 0)).unwrap();
        bad[key] = value;
        assert_eq!(read_one(bad), Ok(0), "{key}");
    }
}

fn read_one(entry: Value) -> Result<usize, String> {
    read(&state(vec![entry], 6, 10)).map(|read| read.len())
}

#[test]
fn what_the_items_say_is_checked_whole() {
    let good = entry(&carried(SESSION, 0)).unwrap();
    // An item the state does not have, or named twice.
    let mut missing = good.clone();
    missing["rest"] = json!(6);
    assert!(read_one(missing).is_err());
    let mut twice = good.clone();
    twice["todo"] = json!(0);
    assert!(read_one(twice).is_err());
    // Too many asks or texts.
    let mut asks = good.clone();
    asks["asks"] = json!(vec![json!({ "request_id": "q", "item": 3 }); MAX_ASKS + 1]);
    assert!(read_one(asks).is_err());
    let mut sent = good.clone();
    sent["sent"] = json!(vec![4; MAX_SENT + 1]);
    assert!(read_one(sent).is_err());
    // A text sent longer than a message.
    let long = state(vec![good.clone()], 6, MAX_SENT_TEXT + 1);
    assert!(read(&long).is_err());
    // More sessions than a state carries.
    let many: Vec<Value> = (0..=MAX_NATIVE_CARRIED).map(|_| json!({})).collect();
    assert!(read(&state(many, 0, 0)).is_err());
}

#[test]
fn a_session_is_carried_once_and_never_also_resumed() {
    let twice = vec![
        entry(&carried(SESSION, 0)).unwrap(),
        entry(&carried(SESSION, 6)).unwrap(),
    ];
    assert!(read(&state(twice, 12, 10)).is_err());
    let mut resumed = state(vec![entry(&carried(SESSION, 0)).unwrap()], 6, 10);
    resumed["native_resumes"] = json!([{ "id": SESSION }]);
    assert!(read(&resumed).is_err());
}

#[test]
fn an_ask_without_its_id_leaves_its_session_out() {
    let mut bad = entry(&carried(SESSION, 0)).unwrap();
    bad["asks"][0]["request_id"] = json!("");
    assert_eq!(read_one(bad), Ok(0));
}

/// A message sent into a turn comes back as one (ADR 0303); with none the field is left out, as an
/// older build wrote it. One that is no text sent, one of two alike or one with no id leaves its
/// session out, which resumes.
#[test]
fn a_message_sent_into_a_turn_comes_back_as_one() {
    let mut plain = carried(SESSION, 0);
    plain.steers.clear();
    let entry_of = |carried: &NativeCarried| entry(carried).unwrap();
    assert!(entry_of(&plain).get("steers").is_none());
    assert_eq!(read(&state(vec![entry_of(&plain)], 6, 2)).unwrap(), [plain]);
    let good = entry_of(&carried(SESSION, 0));
    assert_eq!(
        read(&state(vec![good.clone()], 6, 2)).unwrap()[0].steers,
        carried(SESSION, 0).steers
    );
    let steer = |sent: u64, id: &str| json!({ "sent": sent, "id": id, "next": false });
    for bad in [
        json!([steer(1, "s1")]),
        json!([steer(0, "s1"), steer(0, "s2")]),
        json!([steer(0, "")]),
        json!([steer(0, &"x".repeat(65))]),
        json!([{ "sent": 0, "id": "s1" }]),
        json!("s1"),
    ] {
        let mut entry = good.clone();
        entry["steers"] = bad.clone();
        assert_eq!(read(&state(vec![entry], 6, 2)).unwrap(), [], "{bad}");
    }
}
