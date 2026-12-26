//! What a session taken over from its host drops of its replay, and its note; which sessions
//! are awaited while their hosts are looked for.
//!
//! Must not depend on: a host or the app; the filter alone.

use std::collections::HashSet;
use std::time::{Duration, SystemTime};

use super::{Again, Retold, again, credible, drop_replayed, kept_running};
use crate::carry::host_blob::ToldEnd;
use crate::sessions::driver::claude::wire;
use crate::sessions::driver::event::Event;
use crate::sessions::native::rows::{Kind, Row, Rows};
use crate::sessions::state::Begun;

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
    assert!(matches!(message("u1", "first"), Event::User { ref message, .. } if message.taken));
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

/// No part of a message the transcript drew is drawn again, whichever part: a turn of thinking
/// and text, streamed, leaves its end alone. The same turn, not drawn before, is drawn once.
#[test]
fn a_replayed_turn_shows_none_of_its_streamed_text_again() {
    let lines = include_str!("../../../../../sessions/native/fixtures/made/text.jsonl");
    let turn = || -> Vec<Event> {
        (lines.lines().take(16))
            .map(|line| wire::parse(line.as_bytes()))
            .collect()
    };
    let drawn = |seen: &HashSet<String>| {
        let mut events = turn();
        drop_replayed(seen, &mut Vec::new(), &mut events, &mut Vec::new());
        let mut rows = Rows::new("/work/probe".into());
        for event in events {
            rows.apply(event);
        }
        let replies = |row: &&Row| matches!(row.kind, Kind::Reply { .. });
        let thoughts = |row: &&Row| matches!(row.kind, Kind::Thinking { .. });
        (
            rows.rows().iter().filter(replies).count(),
            rows.rows().iter().filter(thoughts).count(),
            rows.rows().len(),
        )
    };
    let seen = (turn().iter())
        .filter_map(|event| super::super::adopt::uuid(event).map(str::to_owned))
        .collect();
    assert_eq!(drawn(&seen), (0, 0, 1), "its end alone");
    let (replies, thoughts, _) = drawn(&HashSet::new());
    assert_eq!((replies, thoughts), (1, 1));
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

fn told(result: &str, at: SystemTime) -> ToldEnd {
    ToldEnd {
        result: result.to_owned(),
        at,
        unseen: true,
        failed: false,
    }
}

fn result(uuid: Option<&str>) -> Event {
    let mut line = serde_json::json!({ "type": "result", "subtype": "success" });
    if let Some(uuid) = uuid {
        line["uuid"] = uuid.into();
    }
    wire::parse(line.to_string().as_bytes())
}

/// What comes up to the very result told is told; what comes after it is new, another result too.
#[test]
fn only_what_comes_up_to_the_end_told_is_told_again() {
    let end = told("r1", SystemTime::now());
    let mut again = again(Some(&end), &["r0".into(), "r1".into(), "r2".into()]).unwrap();
    let of = |again: &mut Again, event| again.takes(&event);
    assert_eq!(of(&mut again, message("u1", "first")), Retold::Told);
    assert_eq!(of(&mut again, result(Some("r0"))), Retold::Told);
    assert_eq!(of(&mut again, result(None)), Retold::Told);
    assert_eq!(of(&mut again, result(Some("r1"))), Retold::Last(end));
    assert_eq!(of(&mut again, message("u2", "second")), Retold::No);
    assert_eq!(of(&mut again, result(Some("r2"))), Retold::No);
}

/// An end told that the replay lacks, or has twice, or that no blob names: every end is new.
#[test]
fn an_end_not_found_once_in_the_replay_tells_nothing() {
    let end = told("r1", SystemTime::now());
    assert!(again(Some(&end), &[]).is_none());
    assert!(again(Some(&end), &["r2".into(), "r11".into()]).is_none());
    assert!(again(Some(&end), &["r1".into(), "r2".into(), "r1".into()]).is_none());
    assert!(again(None, &["r1".into()]).is_none());
}

/// An end is believed only at a time its process ran by then: neither before it started nor to
/// come.
#[test]
fn an_end_at_no_time_of_its_process_is_not_believed() {
    let started = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let now = started + Duration::from_secs(600);
    let second = Duration::from_secs(1);
    for (at, believed) in [
        (started, true),
        (now, true),
        (started - second, false),
        (now + second, false),
        (SystemTime::UNIX_EPOCH, false),
    ] {
        let end = credible(Some(told("r1", at)), started, now);
        assert_eq!(end.is_some(), believed, "{at:?}");
    }
}

/// A session is done since its turn ended while that end is to come again and was not seen.
#[test]
fn a_session_is_done_since_the_end_told_unless_seen() {
    let mut attaching = super::Attaching::default();
    let ago = Duration::from_secs(60);
    let mut end = told("r1", SystemTime::now() - ago);
    let results = ["r1".to_owned()];
    attaching
        .retold
        .insert(1, again(Some(&end), &results).unwrap());
    end.unseen = false;
    attaching
        .retold
        .insert(2, again(Some(&end), &results).unwrap());
    let Some(Begun::Done(since)) = attaching.ended_before(1) else {
        panic!("done");
    };
    assert!((ago..ago * 2).contains(&since.elapsed()), "{since:?}");
    assert_eq!(attaching.ended_before(2), None, "seen");
    assert_eq!(attaching.ended_before(3), None);
    // One whose turn failed is failed since then.
    (end.unseen, end.failed) = (true, true);
    attaching
        .retold
        .insert(4, again(Some(&end), &results).unwrap());
    assert!(matches!(
        attaching.ended_before(4),
        Some(Begun::TurnFailed(_))
    ));
    // It is asked of no more once it came, nor once the session ended.
    let came = result(Some("r1"));
    assert!(
        attaching
            .retold(1)
            .is_some_and(|again| again.takes(&came) != Retold::No)
    );
    assert!(attaching.retold(1).is_none());
    attaching.ended(2);
    assert!(attaching.retold(2).is_none());
}

/// Nothing resumes a session while the opencode that was told to end runs.
#[cfg(unix)]
#[test]
fn an_opencode_told_to_end_holds_its_session_until_it_has_gone() {
    use oso_platform::process::{Carried, start_time};
    let own = std::process::id();
    let started = start_time(own).unwrap().unwrap();
    let mut attaching = super::Attaching::default();
    assert!(!attaching.still_ends(1));
    attaching.ends(1, Carried::new(own, started));
    // Another process has its number now.
    attaching.ends(2, Carried::new(own, SystemTime::UNIX_EPOCH));
    assert!(attaching.still_ends(1));
    assert!(!attaching.still_ends(2));
}

/// What the person resumes during the look comes once it ends, but not yet one taken over.
#[cfg(unix)]
#[test]
fn a_resume_during_the_look_waits_for_its_end() {
    let mut attaching = super::Attaching::default();
    attaching.looks_for([1, 2]);
    attaching.wants(1);
    attaching.wants(2);
    assert!(attaching.wanted().is_empty());
    attaching.attached.insert(2);
    attaching.looked();
    assert_eq!(attaching.wanted(), [1]);
    // Let through: it runs now, which the caller sees.
    assert!(attaching.awaited(2));
    assert_eq!(attaching.wanted(), [2]);
}

/// One sent into a turn is known by its id (ADR 0303): one the transcript drew is dropped, with its
/// replay, and one it did not shows at once, before any new message.
#[test]
fn a_message_sent_into_a_turn_is_dropped_by_its_id_alone() {
    let seen: HashSet<String> = ["s1", "a1"].map(str::to_owned).into();
    let steered = |id: &str| Event::Steered {
        text: "same words".into(),
        id: id.into(),
    };
    let mut wrote = Vec::new();
    let mut events = vec![
        steered("s1"),
        message("s1", "same words"),
        reply("a1"),
        steered("s2"),
    ];
    assert!(!drop_replayed(
        &seen,
        &mut wrote,
        &mut events,
        &mut Vec::new()
    ));
    assert_eq!(events, [steered("s2")]);
}
