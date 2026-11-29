//! The tests of enghi's calls and of what its answers are taken to say (ADR 0191).
//!
//! Must not depend on: processes or the network; the answers are written by hand.

use std::time::Duration;

use serde_json::{Map, Value, json};

use super::*;
use crate::loopback::{self, Answer, Failure, Port};

const LIMIT: Duration = Duration::from_secs(10);

fn port() -> Port {
    Port::new(7777).unwrap()
}

fn id(n: u64) -> Id {
    Id::of(n).unwrap()
}

/// curl's configuration for `call`, as the transport writes it.
fn config(call: &Call) -> String {
    let request = call
        .request(LIMIT)
        .expect("every call's path is one the loopback takes");
    loopback::config(port(), None, &request)
}

fn line(config: &str, start: &str) -> String {
    (config.lines())
        .find(|line| line.starts_with(start))
        .unwrap_or_else(|| panic!("no {start} in\n{config}"))
        .to_owned()
}

fn every_call() -> Vec<Call> {
    let mut fields = Map::new();
    fields.insert("state".into(), json!("next"));
    vec![
        Call::Status,
        Call::Tasks(List::Inbox),
        Call::Tasks(List::Next),
        Call::CreateTask {
            title: "t".into(),
            note: String::new(),
            url: None,
        },
        Call::PatchTask {
            id: id(3),
            version: 2,
            fields: fields.clone(),
        },
        Call::Projects,
        Call::CreateProject {
            title: "p".into(),
            outcome: String::new(),
        },
        Call::PatchProject {
            id: id(4),
            version: 1,
            fields,
        },
        Call::Stalled,
        Call::Contexts,
        Call::Settings,
        Call::Complete {
            id: id(5),
            skip: false,
        },
        Call::File {
            id: id(6),
            title: "page".into(),
            tags: vec!["a".into()],
        },
        Call::Start(id(7)),
    ]
}

#[test]
fn an_id_is_positive() {
    assert_eq!(Id::of(0), None);
    assert_eq!(Id::of(1).map(Id::get), Some(1));
}

#[test]
fn every_call_goes_to_the_loopback_with_no_token_and_its_route() {
    for call in every_call() {
        let config = config(&call);
        assert!(!config.contains("Authorization"), "{config}");
        let url = line(&config, "url = ");
        assert!(
            url.starts_with("url = \"http://127.0.0.1:7777/api/"),
            "{url}"
        );
        let (method, path) = call.route().split_once(' ').unwrap();
        assert_eq!(
            line(&config, "request = "),
            format!("request = \"{method}\"")
        );
        // The route names the path with its ids left out, and no query.
        assert!(path.starts_with("/api/"), "{path}");
        assert!(!call.route().contains('?'), "{}", call.route());
        assert!(config.contains("max-time = 10"), "{config}");
    }
}

#[test]
fn every_write_carries_a_json_body_as_enghi_asks() {
    for call in every_call() {
        let config = config(&call);
        let writes = !call.route().starts_with("GET ");
        assert_eq!(
            config.contains("header = \"Content-Type: application/json\""),
            writes,
            "{}",
            call.route()
        );
        assert_eq!(
            config.contains("data-binary = "),
            writes,
            "{}",
            call.route()
        );
    }
}

#[test]
fn the_lists_and_the_projects_are_asked_as_enghi_el_does() {
    let url = |call: Call| line(&config(&call), "url = ");
    assert_eq!(
        url(Call::Tasks(List::Inbox)),
        "url = \"http://127.0.0.1:7777/api/tasks?state=inbox&limit=1000\""
    );
    assert_eq!(
        url(Call::Tasks(List::Next)),
        "url = \"http://127.0.0.1:7777/api/tasks?state=next_actions&limit=1000\""
    );
    for (list, state) in [
        (List::Waiting, "waiting"),
        (List::Scheduled, "scheduled"),
        (List::Later, "later"),
        (List::Someday, "someday"),
    ] {
        assert!(url(Call::Tasks(list)).contains(&format!("?state={state}&")));
    }
    assert_eq!(
        url(Call::Projects),
        "url = \"http://127.0.0.1:7777/api/projects?status=active\""
    );
    assert_eq!(
        url(Call::Stalled),
        "url = \"http://127.0.0.1:7777/api/projects/stalled\""
    );
    assert_eq!(
        url(Call::Start(id(7))),
        "url = \"http://127.0.0.1:7777/api/tasks/7/logs\""
    );
    assert_eq!(
        url(Call::Complete {
            id: id(5),
            skip: true
        }),
        "url = \"http://127.0.0.1:7777/api/tasks/5/complete\""
    );
}

#[test]
fn the_bodies_are_those_enghi_reads() {
    let body = |call: Call| {
        let config = config(&call);
        let data = line(&config, "data-binary = ");
        let quoted = data.strip_prefix("data-binary = \"").unwrap();
        let json = quoted.strip_suffix('"').unwrap().replace("\\\"", "\"");
        serde_json::from_str::<Value>(&json.replace("\\\\", "\\")).unwrap()
    };
    assert_eq!(
        body(Call::CreateTask {
            title: "Buy \"milk\"\\".into(),
            note: "n".into(),
            url: Some("https://x.example/".into()),
        }),
        json!({"title": "Buy \"milk\"\\", "note": "n", "url": "https://x.example/"})
    );
    assert_eq!(
        body(Call::CreateTask {
            title: "t".into(),
            note: String::new(),
            url: None,
        }),
        json!({"title": "t"})
    );
    let mut fields = Map::new();
    fields.insert("state".into(), json!("next"));
    // The version goes with every change, so one made meanwhile is left alone.
    assert_eq!(
        body(Call::PatchTask {
            id: id(3),
            version: 2,
            fields
        }),
        json!({"state": "next", "version": 2})
    );
    assert_eq!(
        body(Call::Complete {
            id: id(5),
            skip: false
        }),
        json!({})
    );
    assert_eq!(
        body(Call::Complete {
            id: id(5),
            skip: true
        }),
        json!({"skip": true})
    );
    assert_eq!(
        body(Call::File {
            id: id(6),
            title: "page".into(),
            tags: vec!["a".into(), "b".into()],
        }),
        json!({"title": "page", "body": "", "tags": ["a", "b"]})
    );
    assert_eq!(
        body(Call::Start(id(7))),
        json!({"kind": "start", "body": ""})
    );
    assert_eq!(
        body(Call::CreateProject {
            title: "p".into(),
            outcome: "o".into(),
        }),
        json!({"title": "p", "outcome": "o", "status": "active"})
    );
}

fn answer(status: u16, body: &Value) -> Result<Answer, Failure> {
    Ok(Answer {
        status,
        body: body.to_string().into_bytes(),
    })
}

#[test]
fn a_failure_or_a_refusal_is_said_with_the_address() {
    assert_eq!(read(Err(Failure::NotRunning)), Err(Problem::NotRunning));
    assert_eq!(
        Problem::NotRunning.said(port()),
        "enghi is not running at 127.0.0.1:7777"
    );
    assert!(Problem::NoAnswer.said(port()).contains("did not answer"));
    // Trimmed, then written out.
    let refused = read(answer(
        403,
        &json!({"error": "forbidden", "message": "host \u{202e}x not allowed\n"}),
    ));
    assert_eq!(
        refused,
        Err(Problem::Refused {
            status: 403,
            said: Some("host \\u{202e}x not allowed".into()),
        })
    );
    assert_eq!(
        refused.unwrap_err().said(port()),
        "enghi refused (403): host \\u{202e}x not allowed"
    );
    assert_eq!(
        read(answer(500, &json!("not an object"))),
        Err(Problem::Refused {
            status: 500,
            said: None
        })
    );
    assert_eq!(
        read(answer(
            409,
            &json!({"error": "version_conflict", "message": "m"})
        )),
        Err(Problem::Conflict)
    );
    let unreadable = Ok(Answer {
        status: 200,
        body: b"{".to_vec(),
    });
    assert_eq!(read(unreadable), Err(Problem::Unreadable));
    assert_eq!(read(answer(201, &json!({"a": 1}))), Ok(json!({"a": 1})));
}

#[test]
fn the_status_gives_the_version_written_out() {
    let running = status(&json!({"ok": true, "version": "0.3.13\u{1b}[2J"})).unwrap();
    assert_eq!(running.version, "0.3.13\\u{1b}[2J");
    assert_eq!(status(&json!({"ok": true})).unwrap().version, "");
    assert_eq!(status(&json!([])), Err(Problem::Unreadable));
}

fn task_json(n: u64) -> Value {
    json!({
        "id": n,
        "title": format!("task {n}"),
        "note": "a note",
        "url": "https://example.com/a",
        "state": "inbox",
        "project_id": 9,
        "project_title": "P",
        "context_id": 4,
        "context_name": "@home",
        "waiting_for": "",
        "scheduled_on": "2026-12-01",
        "created_at": "2026-11-29 01:02:03",
        "recurrence": "FREQ=WEEKLY",
        "recurrence_ends_on": "2027-03-31",
        "area_name": "Home",
        "version": 4,
        "working": true,
        "unknown": {"deep": [1, 2, 3]},
    })
}

#[test]
fn a_task_is_read_and_written_out() {
    let task = task(&task_json(3)).unwrap();
    assert_eq!(task.id, id(3));
    assert_eq!(task.title, "task 3");
    assert_eq!(task.note, "a note");
    assert_eq!(task.url, "https://example.com/a");
    assert_eq!(task.state, "inbox");
    assert_eq!(task.project, Some(id(9)));
    assert_eq!(task.project_title, "P");
    assert_eq!(task.context, "@home");
    assert_eq!(task.context_id, Some(id(4)));
    assert_eq!(task.scheduled_on, "2026-12-01");
    assert_eq!(task.created_at, "2026-11-29 01:02:03");
    assert_eq!(task.recurrence, "FREQ=WEEKLY");
    assert_eq!(task.recurrence_ends_on, "2027-03-31");
    assert_eq!(task.area, "Home");
    assert_eq!(task.version, 4);
    assert!(task.working);
    // Every text is written out and cut.
    let mut crafted = task_json(1);
    crafted["title"] = json!(format!("\u{2067}{}", "x".repeat(10_000)));
    crafted["note"] = json!("a\u{200b}b");
    let task = super::task(&crafted).unwrap();
    assert!(task.title.starts_with("\\u{2067}x"), "{}", task.title);
    assert!(task.title.chars().count() <= 501, "{}", task.title.len());
    assert!(task.title.ends_with('…'));
    assert_eq!(task.note, "a\\u{200b}b");
    // A task without a positive whole id is not one.
    for bad in [json!(0), json!(-1), json!("3"), json!(1.5), Value::Null] {
        let mut crafted = task_json(1);
        crafted["id"] = bad.clone();
        assert_eq!(super::task(&crafted), Err(Problem::Unreadable), "{bad}");
    }
}

#[test]
fn a_list_is_cut_at_a_thousand_and_skips_what_is_not_a_task() {
    let many: Vec<Value> = (1..=1500).map(task_json).collect();
    let tasks = tasks(&json!({ "tasks": many })).unwrap();
    assert_eq!(tasks.len(), MAX_ITEMS);
    assert_eq!(tasks[999].id, id(1000));
    // A list keeps no note, which the task list never shows; a task read alone does.
    assert!(tasks.iter().all(|task| task.note.is_empty()));
    assert_eq!(task(&task_json(1)).unwrap().note, "a note");
    let mixed = json!({"tasks": [task_json(1), {"id": 0}, "x", task_json(2)]});
    let ids: Vec<u64> = super::tasks(&mixed)
        .unwrap()
        .iter()
        .map(|t| t.id.get())
        .collect();
    assert_eq!(ids, [1, 2]);
    assert_eq!(
        super::tasks(&json!({"tasks": null})),
        Err(Problem::Unreadable)
    );
    assert_eq!(super::tasks(&json!({})), Err(Problem::Unreadable));
}

#[test]
fn projects_contexts_tags_and_settings_are_read() {
    let mut first = json!({"id": 2, "title": "Move", "status": "active", "version": 3});
    first["next_count"] = json!(0);
    first["url"] = json!("u");
    first["area_name"] = json!("Work\u{7}");
    first["review_on"] = json!("2027-01-04");
    let projects = projects(&json!({"projects": [
        first,
        {"id": "x"},
    ]}))
    .unwrap();
    assert_eq!(projects.len(), 1);
    assert_eq!(projects[0].id, id(2));
    assert_eq!(projects[0].title, "Move");
    assert_eq!(projects[0].status, "active");
    assert_eq!(projects[0].version, 3);
    assert_eq!(projects[0].next_count, 0);
    assert_eq!(projects[0].url, "u");
    assert_eq!(projects[0].area, "Work\\u{7}");
    assert_eq!(projects[0].review_on, "2027-01-04");
    let created = project(&json!({"id": 8, "title": "New"})).unwrap();
    assert_eq!(created.id, id(8));
    assert_eq!(
        stalled(&json!({"projects": [{"id": 2}, {"id": 5}, {"id": -1}]})).unwrap(),
        [id(2), id(5)]
    );
    let listed = json!({"contexts": [
        {"id": 1, "name": "@pc\u{7}"},
        {"id": 2, "name": "@old", "archived": true},
    ]});
    // An archived context is given to no task.
    let contexts = contexts(&listed).unwrap();
    assert_eq!(
        contexts,
        [Context {
            id: id(1),
            name: "@pc\\u{7}".into()
        }]
    );
    assert_eq!(
        settings(&json!({"contexts": true})).unwrap(),
        Settings { contexts: true }
    );
    assert_eq!(
        settings(&json!({"contexts": "yes"})).unwrap(),
        Settings { contexts: false }
    );
    assert_eq!(settings(&json!({})).unwrap(), Settings { contexts: false });
}

#[test]
fn a_completion_a_filing_and_a_start_are_read() {
    let done = completed(&json!({"completed": task_json(1), "next": task_json(2)})).unwrap();
    assert_eq!(done.next.map(|task| task.id), Some(id(2)));
    let done = completed(&json!({"completed": task_json(1)})).unwrap();
    assert_eq!(done.next, None);
    let page =
        filed(&json!({"task": task_json(1), "page": {"slug": "a/b c", "title": "T\n"}})).unwrap();
    // The slug is kept as the server gave it, for a route that encodes it; the title is shown.
    assert_eq!(page.slug, "a/b c");
    assert_eq!(page.title, "T\\u{a}");
    for slug in [json!(""), json!(1), json!("x".repeat(513))] {
        let page = json!({"page": {"slug": slug, "title": "T"}});
        assert_eq!(filed(&page), Err(Problem::Unreadable), "{slug}");
    }
    let started = started(&json!({
        "log": {"kind": "start"}, "created": true, "working": true,
        "paused": [{"id": 4, "title": "other\u{202e}"}],
    }))
    .unwrap();
    assert_eq!(
        started,
        Started {
            created: true,
            paused: vec!["other\\u{202e}".into()],
        }
    );
}
