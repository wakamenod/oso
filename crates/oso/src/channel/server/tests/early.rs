//! An early connection, a bridge's before any call needs it (ADR 0121, "A bridge slot is
//! kept for its first process, as amended"): refused at once, never asked about, when its
//! claim is not believed.
//!
//! Must not depend on: `app` or a window; the stand-in answers in their place.

use serde_json::json;

use super::super::limits::Slot;
use super::super::{MAX_ACCEPTS, MAX_SILENT};
use super::{Client, Running, claim};
use crate::channel::protocol::PROTOCOL_VERSION;
use crate::channel::wire::{TOO_MANY, TOO_MANY_WAIT};

/// A bridge that connects before any call needs it is refused at once if its claim is not
/// believed: nothing asks the person, so its agent's start never waits on them.
#[test]
fn an_early_claim_that_is_not_believed_is_refused_without_asking() {
    let running = Running::new();
    let mut early = running.connect();
    early.send("version", Some(json!({ "session": "s-1", "early": true })));
    claim(&running, "s-1", false);
    let refused = early.reply().unwrap_err();
    assert!(refused.contains("not let in unasked"), "{refused}");
    // The person was not asked: the next connection's question is the next event.
    let mut other = running.connect();
    other.send("version", None);
    running.answer(true);
    other.reply().unwrap();
    // Believed, an early bridge is let in as any.
    let mut bridge = running.connect();
    bridge.send("version", Some(json!({ "session": "s-2", "early": true })));
    claim(&running, "s-2", true);
    assert_eq!(bridge.reply().unwrap()["protocol"], PROTOCOL_VERSION);
    // Early with no session claimed: refused, and nothing reaches the UI.
    let mut nobody = running.connect();
    nobody.send("version", Some(json!({ "early": true })));
    assert!(nobody.reply().unwrap_err().contains("not let in unasked"));
    let mut next = running.connect();
    next.send("version", None);
    running.answer(true);
    next.reply().unwrap();
    // The sessions' socket refuses an early claim it does not believe as any.
    let sessions = Running::sessions();
    let mut early = sessions.connect();
    early.send("version", Some(json!({ "session": "s-1", "early": true })));
    claim(&sessions, "s-1", false);
    assert!(early.reply().unwrap_err().contains("only the bridges"));
}

/// An early claim of `s-1`, which the UI answers with `bridges`, and what it is told.
fn early(running: &Running, bridges: bool) -> (Client, Result<serde_json::Value, String>) {
    let mut early = running.connect();
    early.send("version", Some(json!({ "session": "s-1", "early": true })));
    claim(running, "s-1", bridges);
    let told = early.reply();
    (early, told)
}

/// Many sessions connecting again after a restart take no place a call needs: each early claim
/// that is believed gives its own back.
#[test]
fn a_minutes_early_bridges_leave_room_for_a_call() {
    let running = Running::new();
    let bridges: Vec<_> = (0..MAX_ACCEPTS).map(|_| early(&running, true)).collect();
    assert!(bridges.iter().all(|(_, told)| told.is_ok()));
    let mut call = running.connect();
    call.send("version", Some(json!({ "session": "s-2" })));
    claim(&running, "s-2", true);
    assert_eq!(call.reply().unwrap()["protocol"], PROTOCOL_VERSION);
}

/// One that is not believed counts as any, so nothing knocks without limit.
#[test]
fn a_refused_early_claim_still_counts() {
    let running = Running::new();
    for _ in 0..MAX_ACCEPTS {
        assert!(early(&running, false).1.is_err());
    }
    assert_eq!(running.connect().reply(), Err(TOO_MANY.to_owned()));
}

/// Nor does a bridge that is believed, over and over.
#[test]
fn believed_early_claims_are_held_past_twice_a_minutes_number() {
    let running = Running::new();
    // Kept open, so that no end of one comes between.
    let bridges: Vec<_> = (0..2 * MAX_ACCEPTS)
        .map(|_| early(&running, true))
        .collect();
    assert!(bridges.iter().all(|(_, told)| told.is_ok()));
    assert_eq!(running.connect().reply(), Err(TOO_MANY.to_owned()));
}

/// Connections that say nothing turn a call away in the words `oso mcp` tries again at, and it
/// gets in once they have gone.
#[test]
fn a_call_turned_away_by_silent_connections_gets_in_after_them() {
    let running = Running::new();
    // The places of those that say nothing, taken with no clock of theirs to race.
    let silent: Vec<_> = (0..MAX_SILENT)
        .map(|_| Slot::take(&running.shared.silent, MAX_SILENT).unwrap())
        .collect();
    assert_eq!(running.connect().reply(), Err(TOO_MANY_WAIT.to_owned()));
    drop(silent);
    let mut call = running.connect();
    call.send("version", Some(json!({ "session": "s-1" })));
    claim(&running, "s-1", true);
    assert_eq!(call.reply().unwrap()["protocol"], PROTOCOL_VERSION);
}
