//! The tests of enghi's thread: what `enghi-status` says of each answer, and what goes to curl
//! (ADR 0191).
//!
//! Must not depend on: processes; the transport is a fake, and no page opens.

use std::collections::VecDeque;
use std::time::Duration;

use super::status;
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
