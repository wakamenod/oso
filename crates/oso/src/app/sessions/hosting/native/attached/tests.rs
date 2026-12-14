//! What a session taken over from its host drops of its replay, and its note.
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
    let over = drop_replayed(&seen, &mut wrote, &mut events);
    assert!(over);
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
    assert!(!drop_replayed(&seen, &mut wrote, &mut events));
    assert!(events.is_empty());
    assert_eq!(wrote, ["later"]);
    let mut events = vec![message("u9", "later")];
    assert!(drop_replayed(&seen, &mut wrote, &mut events));
    assert_eq!(uuids(&events), ["wrote later", "u9"]);
}

/// The note says the minutes no oso was attached, rounded up, at least one.
#[test]
fn the_note_says_the_minutes_rounded_up() {
    let note = |secs| kept_running(Duration::from_secs(secs));
    assert_eq!(note(0), "Kept running while oso was not (1 min).");
    assert_eq!(note(61), "Kept running while oso was not (2 min).");
    assert_eq!(note(600), "Kept running while oso was not (10 min).");
}
