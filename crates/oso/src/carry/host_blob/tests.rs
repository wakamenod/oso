//! A host's blob, written and read back (ADR 0312, step 4a).
//!
//! Must not depend on: `app` or a process; the blobs are values.

use std::time::{Duration, SystemTime};

use serde_json::json;

use super::{HostBlob, MAX_BLOB, read, write};
use crate::carry::natives::NativeResume;
use crate::carry::terminals::CarriedBridge;
use crate::channel::protocol::mode::PermissionMode;

const SESSION: &str = "0123abcd-0123-4567-89ab-0123456789ab";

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
        }),
        name: Some("notes".into()),
        bridge: Some(CarriedBridge {
            pid: 4301,
            started: at(1_700_000_001_000_000),
        }),
        turn: Some(at(1_700_000_002_000_000)),
    }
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
        })
    );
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
