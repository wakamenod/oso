//! What oso keeps in a native session's host for the next oso (ADR 0312, section 3, "The
//! metadata blob"; step 4a): written by the oso that owns the host, read back by the one that
//! attaches it, maybe of another version. The host never reads it.
//!
//! Must not depend on: `app` or a process; these are values.
//!
//! - JSON, at most [`MAX_BLOB`] bytes: `{"v": 1, "oso": PID, "session": {"id", "name", "mode",
//!   "model", "effort", "remote"}, "bridge": {"pid", "started"}, "turn": {"started"},
//!   "ended": {"result", "at", "unseen", "failed"}}`, the session as a restart's resume says it
//!   (`natives`), the bridge as a carried one's (`terminals`), the last turn's end told already
//!   by its `result`'s uuid, times in microseconds since the Unix epoch.
//! - The session's `driver` names what it runs on (ADR 0341): one on opencode says it, and none is
//!   Claude's. It is read by itself ([`driver`]), before the host is taken: whether oso knows
//!   it is the caller's to judge.
//! - A session on opencode says more (ADR 0341, step 7.4): `oso` is the one whose socket's name its plugin
//!   knows; `"asks": "own"` that opencode's own configuration says what it asks; the turn's `"own"` that
//!   opencode started it; and `first`, the first message while no line of the host's log is known to have
//!   it, or `"first_left_out"` where it has no room. It is the person's text: it is in the host's memory
//!   alone, and in no report or log.
//! - Additive, as the host's wire: a key this build does not know is passed over, a newer `v`
//!   read for the keys it knows. A field that does not read is left out alone; a blob that is
//!   not a JSON object reads as one that says nothing. The stream's own word wins over what the
//!   blob says (ADR 0281, section 7).

use std::time::{Duration, SystemTime};

use oso_session_host::limits::MAX_BLOB;
use serde_json::{Map, Value, json};

use super::natives::{self, NativeResume};
use super::terminals::{CarriedBridge, micros, parse_bridge};

/// The blob's version, which a reader of any version reads for the keys it knows.
const VERSION: u64 = 1;

/// The `asks` of a session whose asking opencode's own configuration says.
const OWN: &str = "own";

/// The longest session name a blob keeps.
const MAX_NAME: usize = 256;

/// The longest uuid of a `result` a blob keeps.
pub const MAX_RESULT: usize = 64;

/// A turn's end that the oso that wrote the blob told whoever it was for: the next one tells it
/// to no one again ("An end already told, as amended").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToldEnd {
    /// The uuid of the turn's `result`.
    pub result: String,
    /// When it ended.
    pub at: SystemTime,
    /// The person has not seen it: the session is done, or to review.
    pub unseen: bool,
    /// The turn ended with an error: unseen, the session is failed, not done.
    pub failed: bool,
}

/// The first message of a session on opencode, which waits until the session is open.
#[derive(Clone, PartialEq, Eq)]
pub enum First {
    Kept(String),
    /// It has no room in the blob.
    LeftOut,
}

impl std::fmt::Debug for First {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Kept(_) => "Kept(..)",
            Self::LeftOut => "LeftOut",
        })
    }
}

/// What a blob says; each part `None` where it does not say, or did not read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HostBlob {
    /// The oso that started the session, which its bridge looks for (section 7).
    pub oso: Option<u32>,
    pub resume: Option<NativeResume>,
    pub name: Option<String>,
    /// The process the session's bridge slot is bound to.
    pub bridge: Option<CarriedBridge>,
    /// When the turn under way started.
    pub turn: Option<SystemTime>,
    /// The last turn's end told already.
    pub ended: Option<ToldEnd>,
    /// opencode's own configuration says what it asks.
    pub own_permissions: bool,
    /// opencode started the turn under way itself.
    pub own_turn: bool,
    pub first: Option<First>,
}

/// The blob's bytes, `None` if they would pass [`MAX_BLOB`]. A first message with no room is left out, and
/// the blob says so.
#[must_use]
pub fn write(blob: &HostBlob) -> Option<Vec<u8>> {
    let kept = matches!(blob.first, Some(First::Kept(_)));
    write_whole(blob).or_else(|| {
        let first = kept.then_some(First::LeftOut)?;
        write_whole(&HostBlob {
            first: Some(first),
            ..blob.clone()
        })
    })
}

fn write_whole(blob: &HostBlob) -> Option<Vec<u8>> {
    let mut value = json!({ "v": VERSION });
    if let Some(oso) = blob.oso {
        value["oso"] = json!(oso);
    }
    if let Some(resume) = &blob.resume {
        let mut session = natives::entry(resume);
        if let Some(name) = blob.name.as_ref().filter(|name| name.len() <= MAX_NAME) {
            session["name"] = json!(name);
        }
        if blob.own_permissions {
            session["asks"] = json!(OWN);
        }
        value["session"] = session;
    }
    if let Some(bridge) = &blob.bridge
        && let Some(started) = micros(bridge.started)
    {
        value["bridge"] = json!({ "pid": bridge.pid, "started": started });
    }
    if let Some(started) = blob.turn.and_then(micros) {
        value["turn"] = json!({ "started": started });
        if blob.own_turn {
            value["turn"]["own"] = json!(true);
        }
    }
    match &blob.first {
        Some(First::Kept(text)) => value["first"] = json!(text),
        Some(First::LeftOut) => value["first_left_out"] = json!(true),
        None => {}
    }
    if let Some(end) = blob.ended.as_ref().filter(|end| fits(&end.result))
        && let Some(at) = micros(end.at)
    {
        value["ended"] = json!({ "result": end.result, "at": at, "unseen": end.unseen });
        if end.failed {
            value["ended"]["failed"] = json!(true);
        }
    }
    let bytes = serde_json::to_vec(&value).ok()?;
    (bytes.len() <= MAX_BLOB).then_some(bytes)
}

/// What `bytes` say: each part that reads.
#[must_use]
#[cfg_attr(
    not(any(unix, test)),
    expect(dead_code, reason = "hosts run on Unix only")
)]
pub fn read(bytes: &[u8]) -> HostBlob {
    let Some(blob) = object(bytes) else {
        return HostBlob::default();
    };
    let session = blob.get("session").and_then(Value::as_object);
    let is = |object: Option<&Map<String, Value>>, key: &str| {
        object.and_then(|object| object.get(key)?.as_bool()) == Some(true)
    };
    HostBlob {
        oso: (blob.get("oso").and_then(Value::as_u64))
            .and_then(|pid| u32::try_from(pid).ok())
            .filter(|&pid| pid > 1),
        resume: session.and_then(natives::parse_entry),
        name: session.and_then(name),
        bridge: (blob.get("bridge").and_then(Value::as_object))
            .and_then(|bridge| parse_bridge(bridge).ok()),
        turn: (blob.get("turn").and_then(Value::as_object))
            .and_then(|turn| turn.get("started")?.as_u64())
            .and_then(time),
        ended: (blob.get("ended").and_then(Value::as_object)).and_then(ended),
        own_permissions: session.and_then(|session| session.get("asks")?.as_str()) == Some(OWN),
        own_turn: is(blob.get("turn").and_then(Value::as_object), "own"),
        first: match blob.get("first").and_then(Value::as_str) {
            Some(text) => Some(First::Kept(text.to_owned())),
            None => is(Some(&blob), "first_left_out").then_some(First::LeftOut),
        },
    }
}

/// The value of `driver` that `bytes` give the session, as it stands; `None` if they say none.
#[must_use]
#[cfg_attr(
    not(any(unix, test)),
    expect(dead_code, reason = "hosts run on Unix only")
)]
pub fn driver(bytes: &[u8]) -> Option<Value> {
    object(bytes)?.get("session")?.get("driver").cloned()
}

/// The blob `bytes` are, if they are one.
fn object(bytes: &[u8]) -> Option<Map<String, Value>> {
    if bytes.len() > MAX_BLOB {
        return None;
    }
    let Ok(Value::Object(blob)) = serde_json::from_slice::<Value>(bytes) else {
        return None;
    };
    (blob.get("v").and_then(Value::as_u64)).filter(|v| *v >= 1)?;
    Some(blob)
}

/// The end told already that `ended` says, whole: one with a part that does not read says none,
/// and its end is told again.
fn ended(ended: &Map<String, Value>) -> Option<ToldEnd> {
    let result = ended.get("result")?.as_str()?;
    Some(ToldEnd {
        result: fits(result).then(|| result.to_owned())?,
        at: time(ended.get("at")?.as_u64()?)?,
        unseen: ended.get("unseen")?.as_bool()?,
        // An oso before this key says it of no turn.
        failed: ended.get("failed").and_then(Value::as_bool) == Some(true),
    })
}

/// Whether `uuid` is one a blob keeps.
fn fits(uuid: &str) -> bool {
    !uuid.is_empty() && uuid.len() <= MAX_RESULT
}

fn time(micros: u64) -> Option<SystemTime> {
    SystemTime::UNIX_EPOCH.checked_add(Duration::from_micros(micros))
}

fn name(session: &Map<String, Value>) -> Option<String> {
    let name = session.get("name")?.as_str()?;
    (!name.is_empty() && name.len() <= MAX_NAME).then(|| name.to_owned())
}

#[cfg(test)]
mod tests;
