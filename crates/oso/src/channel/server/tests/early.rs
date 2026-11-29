//! An early connection, a bridge's before any call needs it (ADR 0121, "A bridge slot is
//! kept for its first process, as amended"): refused at once, never asked about, when its
//! claim is not believed.
//!
//! Must not depend on: `app` or a window; the stand-in answers in their place.

use serde_json::json;

use super::{Running, claim};
use crate::channel::protocol::PROTOCOL_VERSION;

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
