//! Tests of opencode's extensions to ACP (ADR 0341), over the lines of `acp`'s fixtures.
//!
//! Must not depend on: `app`, threads or a process; these tests drive the pure part only.

use super::*;
use crate::sessions::driver::acp::handshake;
use crate::sessions::driver::acp::tests::{PUBLISHED, RECORDED};
use crate::sessions::driver::acp::tools::ToolCall;
use crate::sessions::driver::acp::{Line, parse};

const ROOT: &str = "ses_0000000000abcdefABCDEF0001";
const CHILD_ID: &str = "ses_0000000000abcdefABCDEF0002";

fn lines(fixture: &str) -> impl Iterator<Item = Line> {
    fixture.lines().map(|line| parse(line.as_bytes()))
}

fn results() -> Vec<Value> {
    let results = lines(RECORDED).filter_map(|line| match line {
        Line::Answer { outcome, .. } => outcome.ok(),
        _ => None,
    });
    results.collect()
}

fn children(fixture: &str) -> Vec<ChildUpdate> {
    let children = lines(fixture).filter_map(|line| match line {
        Line::Other { method, params } if method == CHILD_UPDATE => child_update(&params),
        _ => None,
    });
    children.collect()
}

#[test]
fn the_handshake_says_what_opencode_adds() {
    let agent = handshake::agent(&results()[0]).unwrap();
    assert!(steers(&agent) && sends_children(&agent));
    let bare = handshake::agent(&json!({})).unwrap();
    assert!(!steers(&bare) && !sends_children(&bare));
    let line = handshake::initialize(1, "0", Some(&offered()));
    let sent: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(
        sent["params"]["clientCapabilities"]["_meta"][CHILD_UPDATES],
        true
    );
}

#[test]
fn a_subagents_updates_are_read() {
    let recorded = children(RECORDED);
    let child = Child {
        id: CHILD_ID.to_owned(),
        parent: ROOT.to_owned(),
        depth: Some(1),
        title: Some(Text::new("look", MAX_NAME)),
    };
    assert_eq!(recorded[0].root, ROOT);
    assert_eq!(recorded[0].child, child);
    let running = ChildEvent::Status {
        status: ChildStatus::Running,
        error: None,
    };
    assert_eq!(recorded[0].event, running);
    let ChildEvent::Update(Update::ToolChanged(call)) = &recorded[1].event else {
        panic!("no change of a call");
    };
    assert_eq!(whose(call.meta.as_ref()), Whose::Child(child));

    let ChildEvent::Status { status, error } = &children(PUBLISHED)[0].event else {
        panic!("no status");
    };
    assert_eq!(*status, ChildStatus::Failed);
    assert_eq!(error.as_ref().unwrap().text, "It broke");

    let odd = json!({
        "rootSessionId": "r", "childSessionId": "c", "parentSessionId": "p", "type": "later",
    });
    let odd = child_update(odd.as_object().unwrap()).unwrap();
    assert_eq!(odd.event, ChildEvent::Other("later".to_owned()));
    assert_eq!(child_update(&Map::new()), None);
}

#[test]
fn a_permission_request_says_whose_it_is() {
    let calls: Vec<ToolCall> = lines(RECORDED)
        .filter_map(|line| match line {
            Line::Ask(ask) => Some(ask.call),
            _ => None,
        })
        .collect();
    assert_eq!(whose(calls[0].meta.as_ref()), Whose::Own);
    assert!(matches!(whose(calls[1].meta.as_ref()), Whose::Child(child) if child.id == CHILD_ID));
    // Never the session's own when it cannot be told.
    assert_eq!(whose(Some(&Raw::TooLong)), Whose::Unknown);
    let odd = Raw::Whole(json!({ CHILD: { "id": 1 } }));
    assert_eq!(whose(Some(&odd)), Whose::Unknown);
}

#[test]
fn a_retry_is_read_and_so_is_its_end() {
    let retries: Vec<_> = lines(PUBLISHED)
        .filter_map(|line| match line {
            Line::Update(notice) => notice.meta.as_ref().and_then(retry),
            _ => None,
        })
        .collect();
    let [Retry::Waiting { attempt, at, why }, Retry::Over] = &retries[..] else {
        panic!("{retries:?}");
    };
    assert_eq!((*attempt, why.text.as_str()), (Some(2), "Busy"));
    assert_eq!(at.text, "2026-01-02T03:04:05.000Z");
}

#[test]
fn a_message_into_a_turn_says_whether_it_joined() {
    let results = results();
    let [.., joined, late] = &results[..] else {
        panic!("no answers");
    };
    assert_eq!(steered(joined), Steered::Joined);
    assert_eq!(steered(late), Steered::NoTurn);
    assert_eq!(steered(&Value::Null), Steered::Other(String::new()));
    let sent: Value = serde_json::from_str(&steer(5, ROOT, "wait")).unwrap();
    assert_eq!(sent["method"], "_session/steering");
    assert_eq!(sent["params"]["sessionId"], ROOT);
}

#[test]
fn only_opencodes_own_ids_name_a_conversation() {
    assert!(is_conversation(ROOT));
    assert!(is_conversation(&format!(
        "ses_{}",
        "a".repeat(MAX_CONVERSATION)
    )));
    let long = format!("ses_{}", "a".repeat(MAX_CONVERSATION + 1));
    for id in [
        "",
        "ses_",
        "ses_a/b",
        "ses_é",
        "ses_a b",
        "abc",
        "--help",
        long.as_str(),
    ] {
        assert!(!is_conversation(id), "{id}");
    }
}
