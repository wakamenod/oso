//! The tests of the changes the task list's actions that ask make: each one's calls, in order,
//! with the version read, and what it says (ADR 0191, E4).
//!
//! Must not depend on: processes; the transport is a fake, and no page opens.

use std::time::Duration;

use serde_json::{Value, json};

use super::super::api::Id;
use super::super::route::Route;
use super::super::tests::{Fake, ok, port};
use super::{Change, Context, Read, Target, make};

const LIMIT: Duration = Duration::from_secs(10);

fn id(n: u64) -> Id {
    Id::of(n).unwrap()
}

fn read(n: u64, version: u64, title: &str) -> Read {
    Read {
        id: id(n),
        version,
        title: title.into(),
    }
}

/// What curl was given for one call: its method, its path and its body, if any.
#[derive(Debug, PartialEq)]
struct Sent {
    method: String,
    path: String,
    body: Option<Value>,
}

fn sent(config: &str) -> Sent {
    let value = |key: &str| {
        (config.lines())
            .find_map(|line| line.strip_prefix(key))
            .map(|quoted| serde_json::from_str::<String>(quoted).unwrap())
    };
    let url = value("url = ").unwrap();
    Sent {
        method: value("request = ").unwrap(),
        path: url.trim_start_matches("http://127.0.0.1:7777").to_owned(),
        body: value("data-binary = ").map(|body| serde_json::from_str(&body).unwrap()),
    }
}

fn call(method: &str, path: &str, body: Value) -> Sent {
    Sent {
        method: method.into(),
        path: path.into(),
        body: Some(body),
    }
}

/// Makes `change` against `answers`, in order: what it said, the calls made and the pages
/// opened.
fn made(change: &Change, answers: &[(u16, Value)]) -> (String, Vec<Sent>, Vec<Route>) {
    let mut fake = Fake::default();
    for (status, body) in answers {
        fake.answers.push_back(ok(*status, &body.to_string()));
    }
    let mut opened = Vec::new();
    let mut open = |route: &Route| {
        opened.push(route.clone());
        "Opened it".to_owned()
    };
    let said = make((&mut fake, port(), LIMIT), &mut open, change);
    assert!(fake.answers.is_empty(), "every answer was asked for");
    let calls = fake.configs.iter().map(|config| sent(config)).collect();
    (said, calls, opened)
}

#[test]
fn next_moves_the_task_at_its_version_into_its_project_and_context() {
    let change = Change::ToNext {
        task: read(4, 6, "Call"),
        project: Target::Existing {
            id: id(8),
            title: "House".into(),
        },
        context: Context::Set(id(2)),
        start: false,
    };
    let (said, calls, _) = made(&change, &[(200, json!({}))]);
    assert_eq!(said, "→ Next: Call (House)");
    let body = json!({"state": "next", "project_id": 8, "context_id": 2, "version": 6});
    assert_eq!(calls, [call("PATCH", "/api/tasks/4", body)]);
    // No project and no context clear them; contexts off leave it alone.
    let change = Change::ToNext {
        task: read(4, 6, "Call"),
        project: Target::None,
        context: Context::Clear,
        start: false,
    };
    let (said, calls, _) = made(&change, &[(200, json!({}))]);
    assert_eq!(said, "→ Next: Call");
    let body = json!({"state": "next", "clear_project": true, "clear_context": true, "version": 6});
    assert_eq!(calls, [call("PATCH", "/api/tasks/4", body)]);
    let change = Change::Later {
        task: read(4, 6, "Call"),
        project: Target::Existing {
            id: id(8),
            title: "House".into(),
        },
    };
    let (said, calls, _) = made(&change, &[(200, json!({}))]);
    assert_eq!(said, "→ Later: Call (House)");
    let body = json!({"state": "later", "project_id": 8, "version": 6});
    assert_eq!(calls, [call("PATCH", "/api/tasks/4", body)]);
}

#[test]
fn a_new_project_is_made_first_then_the_task_moves_into_it() {
    let change = Change::ToNext {
        task: read(4, 6, "Call"),
        project: Target::New {
            title: "Garden".into(),
            outcome: "Tidy".into(),
        },
        context: Context::Leave,
        start: false,
    };
    let answers = [
        (201, json!({"id": 30, "title": "Garden", "version": 1})),
        (200, json!({})),
    ];
    let (said, calls, _) = made(&change, &answers);
    assert_eq!(said, "→ Next: Call (Garden)");
    let project = json!({"title": "Garden", "outcome": "Tidy", "status": "active"});
    let task = json!({"state": "next", "project_id": 30, "version": 6});
    assert_eq!(
        calls,
        [
            call("POST", "/api/projects", project),
            call("PATCH", "/api/tasks/4", task)
        ]
    );
    // A task changed meanwhile is left alone, and the project made is said.
    let answers = [
        (201, json!({"id": 30, "title": "Garden"})),
        (409, json!({"error": "version_conflict"})),
    ];
    let (said, _, _) = made(&change, &answers);
    assert_eq!(
        said,
        "Made the project Garden, but: It was changed elsewhere meanwhile, so it was left alone"
    );
    // A project that is not made moves nothing.
    let (said, calls, _) = made(&change, &[(400, json!({"message": "bad"}))]);
    assert_eq!(said, "The project was not made: enghi refused (400): bad");
    assert_eq!(calls.len(), 1);
}

#[test]
fn start_moves_a_task_first_if_asked_then_says_what_it_paused() {
    let change = Change::ToNext {
        task: read(4, 6, "Call"),
        project: Target::None,
        context: Context::Leave,
        start: true,
    };
    let started = json!({"created": true, "paused": [{"title": "Read"}, {"title": "Cook"}]});
    let (said, calls, _) = made(&change, &[(200, json!({})), (201, started)]);
    assert_eq!(said, "→ Next: Call  ▶ Started: Call (⏸ Paused: Read, Cook)");
    assert_eq!(
        calls[1],
        call(
            "POST",
            "/api/tasks/4/logs",
            json!({"kind": "start", "body": ""})
        )
    );
    let change = Change::Start {
        task: read(4, 6, "Call"),
    };
    let (said, calls, _) = made(&change, &[(200, json!({"created": false}))]);
    assert_eq!(said, "Already working on Call");
    assert_eq!(calls.len(), 1);
}

#[test]
fn waiting_rename_and_drop_patch_the_task_at_its_version() {
    let cases = [
        (
            Change::Waiting {
                task: read(4, 6, "Call"),
                who: "Ann".into(),
            },
            json!({"state": "waiting", "waiting_for": "Ann", "version": 6}),
            "→ Waiting: Call (for Ann)",
        ),
        (
            Change::Rename {
                task: read(4, 6, "Call"),
                title: "Call Ann".into(),
            },
            json!({"title": "Call Ann", "version": 6}),
            "Renamed: Call Ann",
        ),
        (
            Change::Drop {
                task: read(4, 6, "Call"),
            },
            json!({"state": "dropped", "version": 6}),
            "Dropped: Call",
        ),
    ];
    for (change, body, expected) in cases {
        let (said, calls, _) = made(&change, &[(200, json!({}))]);
        assert_eq!(said, expected);
        assert_eq!(calls, [call("PATCH", "/api/tasks/4", body)]);
    }
}

#[test]
fn file_files_the_task_and_opens_its_page_by_its_route() {
    let change = Change::File {
        task: read(4, 6, "Call"),
        title: "Calls".into(),
        tags: vec!["phone".into(), "home".into()],
    };
    let page = json!({"task": {"id": 4}, "page": {"slug": "calls/ann", "title": "Calls"}});
    let (said, calls, opened) = made(&change, &[(200, page)]);
    assert_eq!(said, "Filed: Call → Calls");
    let body = json!({"title": "Calls", "body": "", "tags": ["phone", "home"]});
    assert_eq!(calls, [call("POST", "/api/tasks/4/file", body)]);
    assert_eq!(opened, [Route::Wiki("calls/ann".into())]);
    // A page with no slug a route takes opens nothing.
    let page = json!({"page": {"slug": "..", "title": "Calls"}});
    let (said, _, opened) = made(&change, &[(200, page)]);
    assert_eq!(said, "enghi's answer could not be read");
    assert!(opened.is_empty());
}

#[test]
fn to_project_makes_the_project_then_keeps_the_task_as_its_next_action() {
    let change = Change::ToProject {
        task: read(4, 6, "Garden"),
        title: "Garden".into(),
        outcome: String::new(),
        action: "Buy seeds".into(),
        context: Context::Set(id(2)),
    };
    let answers = [
        (201, json!({"id": 30, "title": "Garden"})),
        (200, json!({})),
    ];
    let (said, calls, _) = made(&change, &answers);
    assert_eq!(said, "→ Project: Garden (next: Buy seeds)");
    let task = json!({"state": "next", "project_id": 30, "title": "Buy seeds", "context_id": 2, "version": 6});
    assert_eq!(calls[1], call("PATCH", "/api/tasks/4", task));
    // Its own words kept, its title is not sent.
    let change = Change::ToProject {
        task: read(4, 6, "Garden"),
        title: "Garden".into(),
        outcome: String::new(),
        action: "Garden".into(),
        context: Context::Leave,
    };
    let (_, calls, _) = made(&change, &answers);
    let task = json!({"state": "next", "project_id": 30, "version": 6});
    assert_eq!(calls[1], call("PATCH", "/api/tasks/4", task));
}

#[test]
fn add_next_captures_the_action_then_moves_it_at_the_version_returned() {
    let change = Change::AddNext {
        project: read(8, 2, "House"),
        action: "Paint".into(),
        context: Context::Clear,
    };
    let answers = [(201, json!({"id": 50, "version": 1})), (200, json!({}))];
    let (said, calls, _) = made(&change, &answers);
    assert_eq!(said, "+ Next: Paint (House)");
    assert_eq!(
        calls,
        [
            call("POST", "/api/tasks", json!({"title": "Paint"})),
            call(
                "PATCH",
                "/api/tasks/50",
                json!({"state": "next", "project_id": 8, "clear_context": true, "version": 1})
            )
        ]
    );
    let answers = [
        (201, json!({"id": 50, "version": 1})),
        (409, json!({"error": "version_conflict"})),
    ];
    let (said, _, _) = made(&change, &answers);
    assert!(said.starts_with("Paint waits in the Inbox: "), "{said}");
    // A capture with no version is not moved.
    let (said, calls, _) = made(&change, &[(201, json!({"id": 50}))]);
    assert_eq!(said, "Paint waits in the Inbox: enghi gave it no version");
    assert_eq!(calls.len(), 1);
}

#[test]
fn a_project_is_renamed_and_dropped_at_its_version() {
    let change = Change::ProjectRename {
        project: read(8, 2, "House"),
        title: "Home".into(),
    };
    let (said, calls, _) = made(&change, &[(200, json!({}))]);
    assert_eq!(said, "Renamed: Home");
    let body = json!({"title": "Home", "version": 2});
    assert_eq!(calls, [call("PATCH", "/api/projects/8", body)]);
    let change = Change::ProjectDrop {
        project: read(8, 2, "House"),
    };
    let (said, calls, _) = made(&change, &[(200, json!({}))]);
    assert_eq!(said, "Dropped: House");
    let body = json!({"status": "dropped", "version": 2});
    assert_eq!(calls, [call("PATCH", "/api/projects/8", body)]);
}

#[test]
fn schedule_patches_the_date_the_rule_and_its_end_at_the_version_read() {
    let change = Change::Schedule {
        task: read(4, 6, "Call"),
        on: "2026-12-04".into(),
        rule: "weekly:fri".into(),
        ends: "2027-03-26".into(),
    };
    let (said, calls, _) = made(&change, &[(200, json!({}))]);
    assert_eq!(
        said,
        "→ Scheduled: Call (2026-12-04, weekly:fri until 2027-03-26)"
    );
    let body = json!({
        "state": "scheduled",
        "scheduled_on": "2026-12-04",
        "recurrence": "weekly:fri",
        "recurrence_ends_on": "2027-03-26",
        "version": 6,
    });
    assert_eq!(calls, [call("PATCH", "/api/tasks/4", body)]);
    // Empty texts clear the rule and its end, as enghi.el's do.
    let change = Change::Schedule {
        task: read(4, 6, "Call"),
        on: "2026-12-04".into(),
        rule: String::new(),
        ends: String::new(),
    };
    let (said, calls, _) = made(&change, &[(200, json!({}))]);
    assert_eq!(said, "→ Scheduled: Call (2026-12-04)");
    let body = json!({
        "state": "scheduled",
        "scheduled_on": "2026-12-04",
        "recurrence": "",
        "recurrence_ends_on": "",
        "version": 6,
    });
    assert_eq!(calls, [call("PATCH", "/api/tasks/4", body)]);
    // A task changed meanwhile is left alone.
    let (said, _, _) = made(&change, &[(409, json!({"error": "version_conflict"}))]);
    assert_eq!(
        said,
        "It was changed elsewhere meanwhile, so it was left alone"
    );
}

#[test]
fn a_project_goes_to_someday_with_its_review_date_if_one_was_given() {
    let change = Change::ProjectSomeday {
        project: read(8, 2, "House"),
        review: Some("2027-01-04".into()),
    };
    let (said, calls, _) = made(&change, &[(200, json!({}))]);
    assert_eq!(said, "→ Someday: House (review: 2027-01-04)");
    let body = json!({"status": "someday", "review_on": "2027-01-04", "version": 2});
    assert_eq!(calls, [call("PATCH", "/api/projects/8", body)]);
    // With none, the date it had stays, as enghi.el sends none.
    let change = Change::ProjectSomeday {
        project: read(8, 2, "House"),
        review: None,
    };
    let (said, calls, _) = made(&change, &[(200, json!({}))]);
    assert_eq!(said, "→ Someday: House");
    let body = json!({"status": "someday", "version": 2});
    assert_eq!(calls, [call("PATCH", "/api/projects/8", body)]);
}
