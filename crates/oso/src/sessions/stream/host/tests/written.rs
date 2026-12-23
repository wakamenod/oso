//! Every kind of line a session's stream writes to the CLI, byte for byte (ADR 0341, step 3).
//!
//! Must not depend on: how a line is made: each goes through [`Stream`]'s own calls, and what is
//! compared is what reached the host.
//!
//! - **A step-3 change leaves the snapshots as they are.** It may change how these tests say what
//!   to write, never what is written.
//! - A line's `\n` ends its input frame: one frame for each call is one line, whole.
//! - What a card's answer comes to is held in the app, by the card's `written_tests`.

use std::fmt::Write as _;
use std::time::Instant;

use serde_json::json;

use super::{Played, frame, input_text, played};
use crate::channel::protocol::mode::PermissionMode;
use crate::channel::protocol::permission::MAX_MESSAGE;
use crate::sessions::driver::claude::wire::control::{Answer, INITIALIZE};
use crate::sessions::driver::claude::wire::remote::{Asked, Enable, RemoteId};
use crate::sessions::driver::claude::wire::side::{Fallback, SideAnswer};
use crate::sessions::driver::event::ask::{Reply, With};
use crate::sessions::driver::request::Request;
use crate::sessions::native::control::Control;
use crate::sessions::native::side::{ANSWER_WAIT, Side};
use crate::sessions::stream::{NotSent, Stream};

/// Text that JSON must escape, and text that it need not, between blanks.
const ODD: &str =
    " \n a \"quote\" \\ and\na line\ttab \u{1b}[2J \u{7f} é 日本 \u{2028} </script>\n ";

/// A stream whose lines are read as they are written, and what they said.
struct Lines {
    played: Played,
    said: String,
}

impl Lines {
    /// A stream started with no first message: the first line is `initialize`'s.
    fn started() -> Self {
        let mut lines = Self {
            played: played(None),
            said: String::new(),
        };
        lines.next("initialize");
        lines
    }

    /// The next line written, said under `name`.
    fn next(&mut self, name: &str) -> String {
        let line = input_text(&frame(&mut self.played.host));
        let _ = writeln!(self.said, "== {name}\n{line}");
        line
    }

    /// The line `write` writes, said under `name`.
    fn of(&mut self, name: &str, write: impl FnOnce(&Stream) -> Result<(), NotSent>) -> String {
        write(&self.played.stream).unwrap();
        self.next(name)
    }
}

#[test]
fn messages_and_requests() {
    let mut lines = Lines::started();
    lines.of("message", |stream| stream.send("Do it."));
    lines.of("message, odd", |stream| stream.send(ODD));
    lines.of("message, empty", |stream| stream.send(""));
    lines.of("interrupt", |stream| stream.request(1, Request::Interrupt));
    lines.of("usage", |stream| stream.request(2, Request::GetUsage));
    for (id, breakdown) in [(3, true), (4, false)] {
        lines.of(&format!("usage report, breakdown {breakdown}"), |stream| {
            stream.request(id, Request::UsageReport { breakdown })
        });
    }
    for (id, mode) in (5..).zip(PermissionMode::ALL) {
        lines.of(&format!("mode {mode:?}"), |stream| {
            stream.request(id, Request::SetPermissionMode(mode))
        });
    }
    lines.of("the largest id", |stream| {
        stream.request(u64::MAX, Request::Interrupt)
    });
    insta::assert_snapshot!(lines.said);
}

#[test]
fn remote_control() {
    let id = RemoteId::read("cse_01AbCdEfGhIjKlMnOpQrStUv").unwrap();
    let mut lines = Lines::started();
    lines.of("on", |stream| {
        stream.enable(&Asked::new(7), &Enable::default())
    });
    lines.of("on, named", |stream| {
        let enable = Enable {
            name: Some(ODD),
            ..Enable::default()
        };
        stream.enable(&Asked::new(8), &enable)
    });
    lines.of("on, named, attached again and kept", |stream| {
        let enable = Enable {
            name: Some("fix-login"),
            reattach: Some(&id),
            keep: true,
        };
        stream.enable(&Asked::new(9), &enable)
    });
    lines.of("off", |stream| stream.request(10, Request::RemoteControl));
    insta::assert_snapshot!(lines.said);
}

#[test]
fn side_questions() {
    let now = Instant::now();
    let mut control = Control::started(now);
    control.answered(&Answer {
        id: Some(INITIALIZE),
        ..Answer::default()
    });
    let mut side = Side::default();
    let mut lines = Lines::started();

    let line = side.ask(Some(&mut control), ODD, now).unwrap();
    lines.of("first", |stream| stream.side(line));
    let answer = SideAnswer {
        text: Some(ODD.to_owned()),
        ..SideAnswer::default()
    };
    assert!(side.answered(1, None, Some(&answer)));

    let line = side.ask(Some(&mut control), "And then?", now).unwrap();
    lines.of("with an exchange before it", |stream| stream.side(line));
    let answer = SideAnswer {
        text: Some("Nothing.".to_owned()),
        fallback: Some(Fallback {
            original_model: "a".to_owned(),
            fallback_model: "b".to_owned(),
            notice: "answered by b".to_owned(),
        }),
        ..SideAnswer::default()
    };
    assert!(side.answered(2, None, Some(&answer)));

    let line = side.ask(Some(&mut control), "Why?", now).unwrap();
    lines.of("after another model's answer", |stream| stream.side(line));
    let line = side.cancel(Some(&mut control)).unwrap();
    lines.of("cancelled", |stream| stream.side(line));

    side.ask(Some(&mut control), "Still?", now).unwrap();
    let line = side.due(Some(&mut control), now + ANSWER_WAIT).unwrap();
    lines.of("given up", |stream| stream.side(line));
    insta::assert_snapshot!(lines.said);
}

#[test]
fn answers_and_refusals() {
    let mut lines = Lines::started();
    let input = json!({ "zeta": 1, "command": ODD, "alpha": [null, 1.5, -0.0, 1e300] });
    // The names say what these were when a stream was given a result as JSON.
    lines.of("a result, but the call it names", |stream| {
        let allow = Reply::Allow {
            tool: "Bash".to_owned(),
            input,
            with: With::Nothing,
        };
        stream.answer("11111111-1111-4111-8111-111111111111", allow)
    });
    lines.of("a result that is no object", |stream| {
        let why = "oso's answer was unreadable".to_owned();
        stream.answer("q1", Reply::Deny(why))
    });
    lines.of("a refusal", |stream| {
        stream.answer("q2", Reply::Refuse(ODD.to_owned()))
    });
    // Cut at a character's start: too long for a snapshot.
    let shown = lines.said.clone();
    let long = "é".repeat(MAX_MESSAGE);
    let line = lines.of("a long refusal", |stream| {
        stream.answer("q3", Reply::Refuse(format!("x{long}")))
    });
    let kept = "é".repeat((MAX_MESSAGE - 1) / 2);
    assert_eq!(
        line,
        format!(
            r#"{{"response":{{"error":"x{kept}","request_id":"q3","subtype":"error"}},"type":"control_response"}}"#
        )
    );
    insta::assert_snapshot!(shown);
}
