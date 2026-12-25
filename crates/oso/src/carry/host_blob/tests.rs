//! A host's blob, written and read back (ADR 0312, step 4a).
//!
//! Must not depend on: `app` or a process; the blobs are values.

use std::time::{Duration, SystemTime};

use serde_json::json;

use super::{First, HostBlob, MAX_BLOB, MAX_RESULT, ToldEnd, driver, read, write};
use crate::carry::natives::NativeResume;
use crate::carry::terminals::CarriedBridge;
use crate::channel::protocol::mode::PermissionMode;

const SESSION: &str = "0123abcd-0123-4567-89ab-0123456789ab";
const RESULT: &str = "4567cdef-0123-4567-89ab-0123456789ab";

fn at(micros: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_micros(micros)
}

fn whole() -> HostBlob {
    HostBlob {
        oso: Some(4200),
        resume: Some(NativeResume {
            id: SESSION.to_owned(),
            mode: Some(PermissionMode::Plan),
            model: Some("model".into()),
            effort: Some("high".into()),
            remote: None,
            driver: None,
        }),
        name: Some("notes".into()),
        bridge: Some(CarriedBridge {
            pid: 4301,
            started: at(1_700_000_001_000_000),
        }),
        turn: Some(at(1_700_000_002_000_000)),
        ended: Some(told(RESULT)),
        ..HostBlob::default()
    }
}

fn told(result: &str) -> ToldEnd {
    ToldEnd {
        result: result.to_owned(),
        at: at(1_700_000_001_500_000),
        unseen: true,
        failed: false,
    }
}

/// A failed turn's end says so with a key of its own, which an oso before it passes over; what is
/// no word of it is none.
#[test]
fn an_end_told_says_that_its_turn_failed() {
    let mut blob = whole();
    blob.ended = Some(ToldEnd {
        failed: true,
        ..told(RESULT)
    });
    let bytes = write(&blob).unwrap();
    assert_eq!(read(&bytes), blob);
    let mut value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["ended"]["failed"], true);
    value["ended"]["failed"] = json!("yes");
    let read = read(&serde_json::to_vec(&value).unwrap());
    assert_eq!(read.ended, Some(told(RESULT)));
}

#[test]
fn a_blob_reads_back_as_written() {
    let bytes = write(&whole()).unwrap();
    assert_eq!(read(&bytes), whole());
    let empty = write(&HostBlob::default()).unwrap();
    assert_eq!(read(&empty), HostBlob::default());
}

/// The keys a reader of version 1 reads, so an older oso reads a newer one's blob.
#[test]
fn a_blob_says_what_it_holds_in_its_keys() {
    let bytes = write(&whole()).unwrap();
    let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        value,
        json!({
            "v": 1,
            "oso": 4200,
            "session": {
                "id": SESSION, "name": "notes", "mode": "plan", "model": "model",
                "effort": "high", "remote": null,
            },
            "bridge": { "pid": 4301, "started": 1_700_000_001_000_000_u64 },
            "turn": { "started": 1_700_000_002_000_000_u64 },
            "ended": { "result": RESULT, "at": 1_700_000_001_500_000_u64, "unseen": true },
        })
    );
}

/// An older oso's blob names no end told, so every one is told; and this one's says the rest as
/// an older oso, which passes over the key, reads it.
#[test]
fn an_older_blob_and_an_older_reader_know_no_end_told() {
    let newer: serde_json::Value = serde_json::from_slice(&write(&whole()).unwrap()).unwrap();
    let mut older = newer.clone();
    older.as_object_mut().unwrap().remove("ended");
    let read_older = read(&serde_json::to_vec(&older).unwrap());
    let without = HostBlob {
        ended: None,
        ..whole()
    };
    assert_eq!(read_older, without);
    let rest: serde_json::Value = serde_json::from_slice(&write(&without).unwrap()).unwrap();
    assert_eq!(rest, older, "no other key changed");
    assert_eq!(newer["v"], 1, "an older reader reads version 1");
}

/// An end told whose parts do not all read, or whose id is none or longer than a blob keeps, is
/// not one; the rest of the blob reads.
#[test]
fn an_end_told_that_does_not_read_is_none() {
    let long = "r".repeat(MAX_RESULT + 1);
    let time = 1_700_000_001_500_000_u64;
    let bad = [
        json!(null),
        json!("r1"),
        json!({}),
        json!({ "result": "r1", "at": time }),
        json!({ "result": "r1", "unseen": true }),
        json!({ "at": time, "unseen": true }),
        json!({ "result": "", "at": time, "unseen": true }),
        json!({ "result": long, "at": time, "unseen": true }),
        json!({ "result": 7, "at": time, "unseen": true }),
        json!({ "result": "r1", "at": -1, "unseen": true }),
        json!({ "result": "r1", "at": 1.5, "unseen": true }),
        json!({ "result": "r1", "at": time, "unseen": "yes" }),
    ];
    for ended in bad {
        let blob =
            read(&serde_json::to_vec(&json!({ "v": 1, "oso": 4200, "ended": ended })).unwrap());
        assert_eq!((blob.oso, &blob.ended), (Some(4200), &None), "{ended}");
    }
    // A time past any clock's reads or not, and panics in no case.
    let _ = read(
        &serde_json::to_vec(&json!({
            "v": 1, "ended": { "result": "r1", "at": u64::MAX, "unseen": true },
        }))
        .unwrap(),
    );
    let mut blob = whole();
    blob.ended = Some(told(&long));
    assert_eq!(read(&write(&blob).unwrap()).ended, None);
    blob.ended = Some(told(&"r".repeat(MAX_RESULT)));
    assert_eq!(read(&write(&blob).unwrap()), blob);
}

/// A newer blob reads for what this build knows: its other keys are passed over.
#[test]
fn a_newer_blob_reads_for_the_keys_known() {
    let newer = json!({
        "v": 2, "oso": 4200, "more": [1, 2],
        "session": { "id": SESSION, "name": "notes", "colour": "red" },
    });
    let blob = read(&serde_json::to_vec(&newer).unwrap());
    assert_eq!(blob.oso, Some(4200));
    assert_eq!(blob.resume.unwrap().id, SESSION);
    assert_eq!(blob.name.as_deref(), Some("notes"));
}

/// A field that does not read is left out alone; a blob that is not one says nothing.
#[test]
fn what_does_not_read_is_left_out() {
    let bad = json!({
        "v": 1, "oso": 1,
        "session": { "id": "not an id", "name": "notes" },
        "bridge": { "pid": 4301 },
        "turn": { "started": 1_700_000_002_000_000_u64 },
    });
    let blob = read(&serde_json::to_vec(&bad).unwrap());
    assert_eq!(blob.oso, None, "the first process is no oso");
    assert_eq!(blob.resume, None);
    assert_eq!(blob.name.as_deref(), Some("notes"));
    assert_eq!(blob.bridge, None, "a bridge with no start");
    assert_eq!(blob.turn, Some(at(1_700_000_002_000_000)));
    for nothing in [&b""[..], b"blob", b"[1]", b"{}", br#"{"v":0,"oso":4200}"#] {
        assert_eq!(read(nothing), HostBlob::default(), "{nothing:?}");
    }
}

/// No blob passes the host's bound: one that would is not written, and one longer is not read.
#[test]
fn a_blob_keeps_within_the_bound() {
    let mut long = whole();
    long.resume.as_mut().unwrap().model = Some("m".repeat(MAX_BLOB));
    assert_eq!(write(&long), None);
    let mut padded = write(&whole()).unwrap();
    padded.resize(MAX_BLOB + 1, b' ');
    assert_eq!(read(&padded), HostBlob::default());
}

/// The driver is given as it stands, whatever else of the session reads; Claude's sessions are
/// written with none (ADR 0341).
#[test]
fn a_blobs_driver_is_given_as_it_stands() {
    let given = |blob: serde_json::Value| driver(&serde_json::to_vec(&blob).unwrap());
    assert_eq!(driver(&write(&whole()).unwrap()), None);
    for named in [json!("unknown"), json!("claude"), json!(null), json!(3)] {
        let blob = json!({ "v": 9, "session": { "id": "ses", "driver": named.clone() } });
        assert_eq!(given(blob), Some(named));
    }
    assert_eq!(given(json!({ "v": 1, "driver": "unknown" })), None);
    assert_eq!(given(json!({ "v": 0, "session": { "driver": "x" } })), None);
    assert_eq!(given(json!({ "v": 1, "session": "x" })), None);
    assert_eq!(driver(b"blob"), None);
}

/// What a session on opencode says besides, none of it for Claude's; the first message is shown in no log.
#[test]
fn a_blob_of_a_session_on_opencode_says_what_is_its_own() {
    let mut blob = whole();
    blob.resume.as_mut().unwrap().driver = Some("opencode".into());
    blob.own_permissions = true;
    blob.own_turn = true;
    blob.first = Some(First::Kept("a \"secret\"\nword".into()));
    assert_eq!(read(&write(&blob).unwrap()), blob);
    assert!(!format!("{blob:?}").contains("secret"));
    let claudes: serde_json::Value = serde_json::from_slice(&write(&whole()).unwrap()).unwrap();
    assert!(claudes.get("first").is_none() && claudes["session"].get("asks").is_none());
    assert!(claudes["turn"].get("own").is_none());
}

/// The rest is kept without a first message that has no room.
#[test]
fn a_first_message_with_no_room_is_left_out_and_said() {
    let mut blob = whole();
    blob.first = Some(First::Kept("m".repeat(MAX_BLOB)));
    let kept = read(&write(&blob).unwrap());
    blob.first = Some(First::LeftOut);
    assert_eq!(kept, blob);
}
