//! The tests of enghi's thread: what `enghi-status` says of each answer, and what goes to curl
//! (ADR 0191).
//!
//! Must not depend on: processes; the transport is a fake, and no page opens.

use std::collections::VecDeque;
use std::time::Duration;

use serde_json::{Value, json};

use super::api::Id;
use super::jobs::call_for;
use super::tidy::Tidied;
use super::{At, Captured, Found, Kind, Said, Tidy, capture, status, tidy_capture};
use crate::loopback::{self, Answer, Bearer, Call, Failure, Port, Transport};

/// A transport that answers from a script and keeps curl's configuration of each call.
#[derive(Default)]
pub(super) struct Fake {
    pub(super) answers: VecDeque<Result<Answer, Failure>>,
    pub(super) configs: Vec<String>,
}

impl Transport for Fake {
    fn call(&mut self, port: Port, token: Option<&Bearer>, call: &Call) -> Result<Answer, Failure> {
        self.configs.push(loopback::config(port, token, call));
        self.answers.pop_front().expect("an answer for each call")
    }

    fn call_and_go(&mut self, _: Port, _: Option<&Bearer>, _: &Call) {
        panic!("enghi makes no call at exit");
    }
}

pub(super) fn port() -> Port {
    Port::new(7777).unwrap()
}

fn said(answer: Result<Answer, Failure>) -> (String, Vec<String>) {
    let mut fake = Fake::default();
    fake.answers.push_back(answer);
    let said = status(&mut fake, port(), Duration::from_secs(10));
    (said, fake.configs)
}

pub(super) fn ok(status: u16, body: &str) -> Result<Answer, Failure> {
    Ok(Answer {
        status,
        body: body.as_bytes().to_vec(),
    })
}

#[test]
fn the_status_is_asked_of_the_loopback_with_no_token() {
    let (_, configs) = said(ok(200, r#"{"ok": true, "version": "0.3.13"}"#));
    assert_eq!(configs.len(), 1);
    let config = &configs[0];
    assert!(
        config.contains("url = \"http://127.0.0.1:7777/api/status\"\n"),
        "{config}"
    );
    assert!(config.contains("request = \"GET\"\n"), "{config}");
    assert!(config.contains("max-time = 10\n"), "{config}");
    assert!(!config.contains("Authorization"), "{config}");
}

#[test]
fn the_status_says_the_version_or_why_there_is_none() {
    for (answer, expected) in [
        (
            ok(200, r#"{"ok": true, "version": "0.3.13"}"#),
            "enghi 0.3.13 runs at 127.0.0.1:7777",
        ),
        (ok(200, r#"{"ok": true}"#), "enghi runs at 127.0.0.1:7777"),
        (
            ok(200, "{\"version\": \"1\\u202e2\\u0007\"}"),
            "enghi 1\\u{202e}2\\u{7} runs at 127.0.0.1:7777",
        ),
        (
            Err(Failure::NotRunning),
            "enghi is not running at 127.0.0.1:7777",
        ),
        (
            Err(Failure::NoAnswer),
            "enghi at 127.0.0.1:7777 did not answer in time",
        ),
        (
            ok(
                403,
                r#"{"error": "forbidden", "message": "Host not allowed"}"#,
            ),
            "enghi refused (403): Host not allowed",
        ),
        (ok(200, "<html>"), "enghi's answer could not be read"),
        (ok(200, "[]"), "enghi's answer could not be read"),
    ] {
        assert_eq!(said(answer).0, expected);
    }
}

#[test]
fn enghi_starts_hidden_until_its_url_is_read() {
    let editor = crate::app::starting_editor();
    for name in crate::commands::enghi::HIDDEN {
        assert!(editor.hidden_commands().contains(&name), "{name}");
    }
}

/// The JSON body of curl's configuration `config`.
fn body(config: &str) -> Value {
    let data = (config.lines())
        .find_map(|line| line.strip_prefix("data-binary = \""))
        .expect("a body");
    let json = data.strip_suffix('"').unwrap().replace("\\\"", "\"");
    serde_json::from_str(&json.replace("\\\\", "\\")).unwrap()
}

fn answering(answers: impl IntoIterator<Item = Result<Answer, Failure>>) -> Fake {
    Fake {
        answers: answers.into_iter().collect(),
        configs: Vec::new(),
    }
}

const TIMEOUT: Duration = Duration::from_secs(10);

#[test]
fn a_capture_posts_the_line_alone_and_keeps_the_version_it_returned() {
    let task = json!({"id": 42, "title": "buy milk", "state": "inbox", "version": 3});
    let mut fake = answering([ok(201, &task.to_string())]);
    let captured = capture(&mut fake, port(), TIMEOUT, "buy milk");
    let id = Id::of(42).unwrap();
    assert_eq!(captured, Ok(Captured { id, version: 3 }));
    let config = &fake.configs[0];
    assert!(
        config.contains("url = \"http://127.0.0.1:7777/api/tasks\"\n"),
        "{config}"
    );
    assert!(config.contains("request = \"POST\"\n"), "{config}");
    assert_eq!(body(config), json!({"title": "buy milk"}));
    // An answer with no task is no capture to tidy.
    let mut fake = answering([ok(201, "{}")]);
    assert!(capture(&mut fake, port(), TIMEOUT, "x").is_err());
    let mut fake = answering([Err(Failure::NotRunning)]);
    assert_eq!(
        capture(&mut fake, port(), TIMEOUT, "x"),
        Err("enghi is not running at 127.0.0.1:7777".to_owned())
    );
}

fn tidied() -> Tidied {
    Tidied {
        title: "Buy milk".into(),
        note: "2 l".into(),
        url: None,
    }
}

#[test]
fn the_tidy_changes_the_capture_only_at_the_version_it_returned() {
    let captured = Captured {
        id: Id::of(42).unwrap(),
        version: 3,
    };
    let task = json!({"id": 42, "title": "Buy milk", "version": 4});
    let mut fake = answering([ok(200, &task.to_string())]);
    let said = tidy_capture(
        &mut fake,
        port(),
        TIMEOUT,
        captured,
        &tidied(),
        "buy milk 2l",
    );
    // The answer's words go to the echo area alone.
    assert_eq!(said, Said::Withheld("enghi tidied: Buy milk".into()));
    let config = &fake.configs[0];
    assert!(
        config.contains("url = \"http://127.0.0.1:7777/api/tasks/42\"\n"),
        "{config}"
    );
    assert!(config.contains("request = \"PATCH\"\n"), "{config}");
    assert_eq!(
        body(config),
        json!({"title": "Buy milk", "note": "2 l\n\nCaptured as: buy milk 2l", "version": 3})
    );
    // Changed meanwhile, as when it was sorted or renamed: left alone.
    let conflict = json!({"error": "version_conflict", "message": "m"});
    let mut fake = answering([ok(409, &conflict.to_string())]);
    let said = tidy_capture(
        &mut fake,
        port(),
        TIMEOUT,
        captured,
        &tidied(),
        "buy milk 2l",
    );
    assert_eq!(
        said,
        Said::Plain("The capture was changed meanwhile, so its tidy was left out".into())
    );
    let mut fake = answering([ok(500, r#"{"error": "x", "message": "Buy milk"}"#)]);
    let said = tidy_capture(
        &mut fake,
        port(),
        TIMEOUT,
        captured,
        &tidied(),
        "buy milk 2l",
    );
    assert_eq!(
        said,
        Said::Plain("The capture's tidy was refused (500)".into())
    );
}

#[test]
fn enghi_refusing_a_capture_is_said_by_its_status_alone() {
    // What enghi says could repeat the line, which stays out of `*Messages*`.
    let refused = json!({"error": "bad_request", "message": "title too long: buy milk"});
    let mut fake = answering([ok(400, &refused.to_string())]);
    let said = capture(&mut fake, port(), TIMEOUT, "buy milk");
    assert_eq!(said, Err("enghi refused the capture (400)".to_owned()));
}

fn at() -> At {
    At {
        port: port(),
        curl: std::path::PathBuf::from("/usr/bin/curl"),
        timeout: TIMEOUT,
    }
}

/// What a capture of `buy milk` to tidy with `haiku` found, enghi answering `task`.
fn captured(task: &Value) -> Found {
    let mut fake = answering([ok(201, &task.to_string())]);
    let kind = Kind::Capture {
        text: "buy milk".into(),
        tidy: Tidy::With("haiku".into()),
    };
    call_for(&mut fake, &at(), kind)
}

#[test]
fn a_capture_keeps_where_it_went_for_its_tidy_and_needs_a_version() {
    let Found::Captured {
        captured: got,
        tidy,
        at: went,
        ..
    } = captured(&json!({"id": 42, "title": "buy milk", "version": 3}))
    else {
        panic!("no capture");
    };
    assert_eq!(got.version, 3);
    assert_eq!(tidy, Tidy::With("haiku".into()));
    // Its change goes where the capture went, whatever `[enghi]` says by then.
    assert_eq!(went, at());
    // With no version, no change could be guarded: no tidy.
    let Found::Captured { tidy, .. } = captured(&json!({"id": 42, "title": "buy milk"})) else {
        panic!("no capture");
    };
    assert_eq!(tidy, Tidy::NoVersion);
}
