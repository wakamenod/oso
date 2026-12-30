//! Tests of how a session of opencode's starts: each order its answers may come in, each limit,
//! and that no message goes without the plugin's word.
//!
//! Must not depend on: threads or processes; the time is made.

use serde_json::json;

use super::*;
use crate::sessions::driver::acp::fields::Text;

fn agent(version: &str) -> Outcome<Agent> {
    Ok(Agent {
        version: Text::new(version, 64),
        ..Agent::default()
    })
}

fn refused<T>(code: i64, name: &str) -> Outcome<T> {
    Err(Refusal::Failed(Failure {
        code: Some(code),
        message: Text::new("no", 64),
        data: Some(Raw::Whole(json!({ "errorName": name }))),
    }))
}

/// A start whose `session/new` was sent.
fn asked() -> Begin {
    let mut begin = Begin::new(Some("go".to_owned()));
    assert_eq!(begin.greeted(&agent("2.6.7")), Some(Next::Open));
    begin
}

fn ready() -> Option<Next> {
    Some(Next::Ready(Some("go".to_owned())))
}

#[test]
fn the_first_message_goes_once_with_the_session_and_the_word_in_either_order() {
    let mut begin = asked();
    assert_eq!(begin.opened(&Ok(Opened::default()), true), None, "no word");
    assert!(!begin.takes_messages());
    assert_eq!(begin.word(true), ready());
    assert!(begin.takes_messages());
    assert_eq!(begin.word(true), None, "once");

    let mut begin = asked();
    assert_eq!(begin.word(true), None, "no session");
    assert!(!begin.takes_messages());
    assert_eq!(begin.opened(&Ok(Opened::default()), true), ready());
    assert!(begin.takes_messages());
}

#[test]
fn no_message_goes_while_the_word_does_not_stand() {
    let mut begin = asked();
    begin.word(true);
    begin.word(false);
    assert_eq!(begin.opened(&Ok(Opened::default()), true), None);
    assert_eq!(begin.word(true), ready());
    // Later too, as when opencode loads the plugin again.
    begin.word(false);
    assert!(!begin.takes_messages());
    assert_eq!(begin.word(true), None, "the first is not sent again");
    assert!(begin.takes_messages());
}

#[test]
fn only_a_version_oso_knows_is_asked_for_a_session() {
    for (version, known) in [
        ("2.6.0", true),
        ("2.10.1", true),
        ("2.7.0-beta.1", true),
        ("2.5.9", false),
        ("3.0.0", false),
        ("1.9.0", false),
        ("", false),
        ("v2.6.7", false),
        ("2", false),
    ] {
        let mut begin = Begin::new(None);
        let fail = Next::Fail(Why::Version(version.to_owned()));
        let next = if known { Next::Open } else { fail };
        assert_eq!(begin.greeted(&agent(version)), Some(next), "{version}");
        assert_eq!(begin.opened(&Ok(Opened::default()), true), None);
        assert_eq!(begin.word(true).is_some(), known, "{version}");
    }
}

#[test]
fn a_version_oso_was_not_tested_with_is_told_and_starts() {
    for (version, told) in [
        ("2.6.0", false),
        ("2.6.7", false),
        ("2.7.0", true),
        ("2.10.1", true),
        // These do not start, and say so by themselves.
        ("2.5.9", false),
        ("3.0.0", false),
        ("", false),
    ] {
        let mut begin = Begin::new(None);
        assert_eq!(begin.untested(), None, "nothing said yet");
        begin.greeted(&agent(version));
        assert_eq!(begin.untested(), told.then_some(version), "{version}");
    }
}

#[test]
fn a_session_refused_as_the_models_are_not_read_is_asked_for_again() {
    let mut begin = asked();
    assert!(!begin.again(), "it was not refused");
    let wait = Some(Next::Wait);
    assert_eq!(
        begin.opened(&refused(-32603, "CatalogNotReady"), false),
        wait
    );
    assert!(begin.again());
    assert!(!begin.again(), "once a refusal");
    let fail = Some(Next::Fail(Why::Refused("no".to_owned())));
    assert_eq!(begin.opened(&refused(-32603, "Other"), false), fail);
    assert!(!begin.again());
    assert_eq!(begin.word(true), None);
}

#[test]
fn a_failed_start_says_why_and_takes_no_message() {
    let fail = |why| Some(Next::Fail(why));
    let mut begin = asked();
    assert_eq!(
        begin.opened(&refused(-32000, "x"), false),
        fail(Why::SignedOut)
    );
    let mut begin = asked();
    assert_eq!(
        begin.opened(&Ok(Opened::default()), false),
        fail(Why::Unread)
    );
    let mut begin = Begin::new(Some("go".to_owned()));
    assert_eq!(begin.greeted(&Err(Refusal::Unread)), fail(Why::Unread));
    assert_eq!(begin.word(true), None);
    assert!(!begin.takes_messages());
}

#[test]
fn a_slow_start_is_said_once_and_ends_at_the_limit() {
    let now = Instant::now();
    let mut clock = Clock::new(now);
    assert_eq!((clock.due(now), clock.next()), (None, now + SLOW));
    clock.waits(now);
    assert_eq!(clock.next(), now + AGAIN);
    assert_eq!(clock.due(now + AGAIN), Some(Due::Again));
    assert_eq!((clock.due(now + AGAIN), clock.next()), (None, now + SLOW));
    assert_eq!(clock.due(now + SLOW), Some(Due::Slow));
    assert_eq!((clock.due(now + SLOW), clock.next()), (None, now + LIMIT));
    // Refused again and again, it still ends.
    clock.waits(now + LIMIT);
    assert_eq!(clock.due(now + LIMIT), Some(Due::Over));
}

/// A time that came is over once it was acted on, or the loop that waits for it would never rest: at most two
/// come at once, and the limit ends the start itself.
#[test]
fn no_time_that_came_stays() {
    let now = Instant::now();
    let at = [0, 500, 999, 1_000, 9_999, 10_000, 10_500, 119_999].map(Duration::from_millis);
    for (refused, looked) in at
        .iter()
        .flat_map(|refused| at.map(|looked| (*refused, looked)))
    {
        let mut clock = Clock::new(now);
        clock.waits(now + refused);
        let _ = (clock.due(now + looked), clock.due(now + looked));
        assert!(clock.next() > now + looked, "{refused:?} {looked:?}");
    }
}

/// The refusal of a conversation that moved, as measured, says where it works now.
#[test]
fn a_conversation_that_works_elsewhere_says_where() {
    let refusal = |data| {
        Err(Refusal::Failed(Failure {
            code: Some(-32602),
            message: Text::new("no", 64),
            data: Some(Raw::Whole(data)),
        }))
    };
    let whole = json!({ "sessionId": "ses_1", "cwd": "/a", "directory": "/b" });
    assert_eq!(
        asked().opened(&refusal(whole), false),
        Some(Next::Fail(Why::Elsewhere("/b".to_owned())))
    );
    for data in [
        json!({ "sessionId": "ses_1" }),
        json!({ "sessionId": "ses_1", "cwd": "/a", "directory": 3 }),
        json!({ "directory": "/b" }),
        json!(null),
    ] {
        assert_eq!(
            asked().opened(&refusal(data.clone()), false),
            Some(Next::Fail(Why::Refused("no".to_owned()))),
            "{data}"
        );
    }
}
