//! What a session taken over from its host drops of its replay, and its note; which sessions
//! are awaited while their hosts are looked for.
//!
//! Must not depend on: a host or the app; the filter alone.

use std::collections::HashSet;
use std::time::Duration;

use super::{drop_replayed, kept_running};
use crate::sessions::native::wire::{self, Event};

fn message(uuid: &str, text: &str) -> Event {
    let line = serde_json::json!({
        "type": "user",
        "uuid": uuid,
        "isReplay": true,
        "message": { "role": "user", "content": text },
    });
    wire::parse(line.to_string().as_bytes())
}

fn reply(uuid: &str) -> Event {
    let line = serde_json::json!({
        "type": "assistant",
        "uuid": uuid,
        "message": { "id": "m", "role": "assistant", "content": [{ "type": "text", "text": "ok" }] },
    });
    wire::parse(line.to_string().as_bytes())
}

fn partial() -> Event {
    let line = serde_json::json!({
        "type": "stream_event",
        "event": { "type": "content_block_delta", "index": 0, "delta": { "type": "text_delta", "text": "o" } },
    });
    wire::parse(line.to_string().as_bytes())
}

fn uuids(events: &[Event]) -> Vec<String> {
    (events.iter())
        .map(|event| match event {
            Event::Wrote(text) => format!("wrote {text}"),
            event => super::super::adopt::uuid(event).unwrap_or("-").to_owned(),
        })
        .collect()
}

/// What the transcript drew is dropped with the person's message it replays and the parts of
/// a streamed one; a message written and not drawn goes just before the first new message, and
/// after that nothing is dropped.
#[test]
fn a_replay_drops_what_the_transcript_drew() {
    let seen: HashSet<String> = ["u1", "a1"].map(str::to_owned).into();
    let mut wrote = Vec::new();
    assert!(matches!(message("u1", "first"), Event::User(ref user) if user.replay));
    let mut events = vec![
        Event::Wrote("first".into()),
        message("u1", "first"),
        partial(),
        reply("a1"),
        Event::Wrote("second".into()),
        Event::Wrote("third".into()),
        message("u2", "second"),
        partial(),
        reply("a1"),
    ];
    let mut again = Vec::new();
    let over = drop_replayed(&seen, &mut wrote, &mut events, &mut again);
    assert!(over);
    assert!(again.is_empty(), "no call: {again:?}");
    assert_eq!(
        uuids(&events),
        ["wrote second", "wrote third", "u2", "-", "a1"]
    );
    assert!(wrote.is_empty());
}

/// Until a message the transcript did not draw comes, what was written waits.
#[test]
fn what_was_written_waits_for_the_first_new_message() {
    let seen: HashSet<String> = ["a1"].map(str::to_owned).into();
    let mut wrote = Vec::new();
    let mut events = vec![Event::Wrote("later".into()), reply("a1")];
    assert!(!drop_replayed(
        &seen,
        &mut wrote,
        &mut events,
        &mut Vec::new()
    ));
    assert!(events.is_empty());
    assert_eq!(wrote, ["later"]);
    let mut events = vec![message("u9", "later")];
    assert!(drop_replayed(
        &seen,
        &mut wrote,
        &mut events,
        &mut Vec::new()
    ));
    assert_eq!(uuids(&events), ["wrote later", "u9"]);
}

/// A dropped message's calls are said again, as its process still runs them (step 7a-2); a
/// message kept says its own.
#[test]
fn the_calls_of_a_dropped_message_are_said_again() {
    let call = |uuid: &str, id: &str| {
        let line = serde_json::json!({
            "type": "assistant",
            "uuid": uuid,
            "message": { "id": uuid, "role": "assistant", "content": [
                { "type": "tool_use", "id": id, "name": "Bash", "input": { "command": "make" } },
            ] },
        });
        wire::parse(line.to_string().as_bytes())
    };
    let seen: HashSet<String> = ["a1"].map(str::to_owned).into();
    let mut events = vec![call("a1", "t1"), call("a2", "t2")];
    let mut again = Vec::new();
    assert!(drop_replayed(
        &seen,
        &mut Vec::new(),
        &mut events,
        &mut again
    ));
    assert_eq!(again, ["t1"]);
    assert_eq!(uuids(&events), ["a2"]);
}

/// The note says the minutes no oso was attached, rounded up, at least one.
#[test]
fn the_note_says_the_minutes_rounded_up() {
    let note = |secs| kept_running(Duration::from_secs(secs));
    assert_eq!(note(0), "Kept running while oso was not (1 min).");
    assert_eq!(note(61), "Kept running while oso was not (2 min).");
    assert_eq!(note(600), "Kept running while oso was not (10 min).");
}

/// Before the record is read, a session with no process may be awaited, where hosts may be
/// attached; after, only those looked for, and once the look ended, only those taken over.
#[test]
#[cfg(unix)]
fn a_session_is_awaited_until_its_look_ends_without_it() {
    let mut attaching = super::Attaching::default();
    let may = cfg!(target_os = "macos");
    assert_eq!(attaching.awaits(1), may);
    attaching.looks_for([1, 2]);
    assert!(attaching.awaits(1) && attaching.awaits(2) && !attaching.awaits(3));
    attaching.attached.insert(2);
    attaching.looked();
    assert!(!attaching.awaits(1) && attaching.awaits(2));
    assert!(attaching.awaited(2));
    assert!(!attaching.awaits(2) && !attaching.awaited(2));
}
