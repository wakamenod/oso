//! The tests of what enghi's thread does for the task list: the calls that bring the lists,
//! and each change's call and what it says (ADR 0191, E3).
//!
//! Must not depend on: processes; the transport is a fake.

use std::time::Duration;

use serde_json::{Value, json};

use super::super::api::Id;
use super::super::tests::{Fake, ok, port};
use super::{Act, act, fetch};

const LIMIT: Duration = Duration::from_secs(10);

fn id(n: u64) -> Id {
    Id::of(n).unwrap()
}

fn tasks(ids: &[u64], created: &[&str]) -> String {
    let tasks: Vec<Value> = (ids.iter().zip(created))
        .map(|(n, at)| json!({"id": n, "title": format!("t{n}"), "created_at": at, "version": 1}))
        .collect();
    json!({ "tasks": tasks }).to_string()
}

/// A fake that answers the eight calls of the lists.
fn listing() -> Fake {
    let mut fake = Fake::default();
    fake.answers.push_back(ok(
        200,
        &tasks(&[1, 2], &["2026-11-29 00:00:00", "2026-11-01 00:00:00"]),
    ));
    for n in 0..5 {
        fake.answers.push_back(ok(200, &tasks(&[10 + n], &[""])));
    }
    let projects = json!({"projects": [{"id": 7, "title": "P"}, {"id": 8, "title": "Q"}]});
    fake.answers.push_back(ok(200, &projects.to_string()));
    fake.answers
        .push_back(ok(200, &json!({"projects": [{"id": 8}]}).to_string()));
    fake
}

fn url_line(config: &str) -> &str {
    config
        .lines()
        .find(|line| line.starts_with("url = "))
        .unwrap()
}

#[test]
fn the_lists_are_the_six_task_lists_then_the_projects_and_the_stalled_ones() {
    let mut fake = listing();
    let lists = fetch(&mut fake, port(), LIMIT).unwrap();
    let urls: Vec<&str> = fake.configs.iter().map(|c| url_line(c)).collect();
    assert_eq!(
        urls,
        [
            "url = \"http://127.0.0.1:7777/api/tasks?state=inbox&limit=1000\"",
            "url = \"http://127.0.0.1:7777/api/tasks?state=next_actions&limit=1000\"",
            "url = \"http://127.0.0.1:7777/api/tasks?state=waiting&limit=1000\"",
            "url = \"http://127.0.0.1:7777/api/tasks?state=scheduled&limit=1000\"",
            "url = \"http://127.0.0.1:7777/api/tasks?state=later&limit=1000\"",
            "url = \"http://127.0.0.1:7777/api/tasks?state=someday&limit=1000\"",
            "url = \"http://127.0.0.1:7777/api/projects?status=active\"",
            "url = \"http://127.0.0.1:7777/api/projects/stalled\"",
        ]
    );
    // The Inbox oldest first; each list holds its own.
    let ids = |at: usize| -> Vec<u64> { lists.tasks[at].iter().map(|t| t.id.get()).collect() };
    assert_eq!(ids(0), [2, 1]);
    assert_eq!(ids(1), [10]);
    assert_eq!(ids(5), [14]);
    assert_eq!(lists.projects.len(), 2);
    assert!(lists.stalled.contains(&id(8)) && !lists.stalled.contains(&id(7)));
}

#[test]
fn a_failed_call_stops_the_lists_and_says_why() {
    let mut fake = Fake::default();
    fake.answers.push_back(ok(200, &tasks(&[1], &[""])));
    fake.answers
        .push_back(Err(crate::loopback::Failure::NotRunning));
    let said = fetch(&mut fake, port(), LIMIT).unwrap_err();
    assert_eq!(said.said(port()), "enghi is not running at 127.0.0.1:7777");
    assert_eq!(fake.configs.len(), 2);
    let mut fake = Fake::default();
    fake.answers.push_back(ok(200, "{}"));
    let said = fetch(&mut fake, port(), LIMIT).unwrap_err();
    assert_eq!(said.said(port()), "enghi's answer could not be read");
}

fn body(config: &str) -> Value {
    let line = (config.lines())
        .find(|line| line.starts_with("data-binary = "))
        .unwrap();
    let quoted = line.trim_start_matches("data-binary = ");
    let unquoted: String = serde_json::from_str(quoted).unwrap();
    serde_json::from_str(&unquoted).unwrap()
}

fn said_of(change: &Act, answer: &str) -> (String, Vec<String>) {
    let mut fake = Fake::default();
    fake.answers.push_back(ok(200, answer));
    let said = act(&mut fake, port(), LIMIT, change);
    (said, fake.configs)
}

#[test]
fn someday_and_a_project_s_done_carry_the_version_read() {
    let someday = Act::Someday {
        id: id(12),
        version: 5,
        title: "Read\\u{202e}".into(),
    };
    let (said, configs) = said_of(&someday, "{}");
    assert_eq!(said, "→ Someday: Read\\u{202e}");
    assert!(
        configs[0].contains("request = \"PATCH\"\n"),
        "{}",
        configs[0]
    );
    assert!(url_line(&configs[0]).ends_with("/api/tasks/12\""));
    assert_eq!(body(&configs[0]), json!({"state": "someday", "version": 5}));
    let done = Act::ProjectDone {
        id: id(3),
        version: 9,
        title: "Move".into(),
    };
    let (said, configs) = said_of(&done, "{}");
    assert_eq!(said, "Done: Move");
    assert!(url_line(&configs[0]).ends_with("/api/projects/3\""));
    assert_eq!(body(&configs[0]), json!({"status": "done", "version": 9}));
}

#[test]
fn done_and_skip_complete_and_say_the_next_date() {
    let done = Act::Done {
        id: id(4),
        title: "Water".into(),
    };
    let next = json!({"completed": {"id": 4}, "next": {"id": 5, "scheduled_on": "2026-12-06"}});
    let (said, configs) = said_of(&done, &next.to_string());
    assert_eq!(said, "Done: Water (next: 2026-12-06)");
    assert!(url_line(&configs[0]).ends_with("/api/tasks/4/complete\""));
    assert_eq!(body(&configs[0]), json!({}));
    let (said, _) = said_of(&done, r#"{"completed": {"id": 4}}"#);
    assert_eq!(said, "Done: Water");
    let skip = Act::Skip {
        id: id(4),
        title: "Water".into(),
    };
    let (said, configs) = said_of(&skip, &next.to_string());
    assert_eq!(said, "Skipped: Water (next: 2026-12-06)");
    assert_eq!(body(&configs[0]), json!({"skip": true}));
}

#[test]
fn a_change_made_meanwhile_or_refused_is_said() {
    let someday = Act::Someday {
        id: id(12),
        version: 5,
        title: "Read".into(),
    };
    let mut fake = Fake::default();
    fake.answers
        .push_back(ok(409, r#"{"error": "version_conflict", "message": "x"}"#));
    assert_eq!(
        act(&mut fake, port(), LIMIT, &someday),
        "It was changed elsewhere meanwhile, so it was left alone"
    );
    let mut fake = Fake::default();
    fake.answers.push_back(ok(
        404,
        r#"{"error": "not_found", "message": "no task\u0007"}"#,
    ));
    assert_eq!(
        act(&mut fake, port(), LIMIT, &someday),
        "enghi refused (404): no task\\u{7}"
    );
}
