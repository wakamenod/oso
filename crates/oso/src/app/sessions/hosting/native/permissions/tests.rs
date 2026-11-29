//! Whether a request says the same of a call as the session's stream (ADR 0165, step 2).
//!
//! Must not depend on: a window or a socket; plain values stand in for the rows.

use serde_json::json;

use super::{Denied, denial, made_of, says_the_same};
use crate::channel::protocol::Op;
use crate::channel::protocol::permission::Call;
use crate::channel::{Connection, Event, Request};
use crate::sessions::native::asks::Made;
use crate::sessions::native::request::questions::Unasked;
use crate::sessions::native::rows::{Tool, ToolState};
use crate::sessions::native::wire::tools::decode;

fn tool(name: &str, input: &serde_json::Value) -> Tool {
    Tool {
        id: "t".into(),
        name: name.into(),
        input: decode(name, Some(input)),
        streamed: 0,
        state: ToolState::Running,
        result: None,
        progress: None,
        folded: true,
        apart: false,
        approved: None,
        allowed: None,
        waiting: false,
        answered: None,
    }
}

#[test]
fn a_request_must_say_of_the_call_what_the_stream_does() {
    let input = json!({"command": "ls"});
    let shown = tool("Bash", &input);
    assert!(says_the_same(&shown, Some(&input)));
    assert!(says_the_same(
        &shown,
        Some(&json!({"command": "ls", "timeout": 5}))
    ));
    assert!(!says_the_same(
        &shown,
        Some(&json!({"command": "rm -rf ~"}))
    ));
    assert!(!says_the_same(&shown, None), "the stream read it whole");
}

#[test]
fn a_plans_stream_carries_none_so_its_id_and_tool_match() {
    let stream = tool("ExitPlanMode", &json!({}));
    assert!(says_the_same(&stream, Some(&json!({"plan": "Do it."}))));
    assert!(!says_the_same(&stream, None));
}

/// What the socket's thread makes of a permission request of `tool` with `input`.
fn made(tool: &str, input: serde_json::Value) -> Made {
    let request = Request {
        connection: Connection { run: 1, number: 1 },
        event: Event::Op(Op::Permission(Call {
            tool_name: tool.into(),
            tool_use_id: "t1".into(),
            input: Some(input),
        })),
        reply: None,
    };
    made_of(&request)
}

/// Questions are read and made blocks of on the socket's thread, or denied unasked over a bound,
/// whole or not at all: none is cut; a call has its block, and a plan its card.
#[test]
fn questions_are_made_on_the_sockets_thread_or_denied_unasked_over_a_bound() {
    let question = |n: usize| json!({"question": format!("Q{n}?"), "options": [{"label": "A"}]});
    let four: Vec<_> = (0..4).map(question).collect();
    let made_four = made("AskUserQuestion", json!({ "questions": four }));
    let Made::Questions(asking) = made_four else {
        panic!("{made_four:?}");
    };
    assert_eq!(asking.questions().place(), (1, 4));
    let five: Vec<_> = (0..5).map(question).collect();
    let made_five = made("AskUserQuestion", json!({ "questions": five }));
    assert!(
        matches!(made_five, Made::Unasked(Unasked::Questions(5))),
        "{made_five:?}"
    );
    let ten: Vec<_> = (0..10).map(|n| json!({"label": format!("L{n}")})).collect();
    let made_ten = made(
        "AskUserQuestion",
        json!({"questions": [{"question": "Which?", "options": ten}]}),
    );
    assert!(matches!(made_ten, Made::Unasked(Unasked::Options(10))));
    let long = "x".repeat(8 << 10 | 1);
    let made_long = made(
        "AskUserQuestion",
        json!({"questions": [{"question": long, "options": [{"label": "A"}]}]}),
    );
    assert!(matches!(made_long, Made::Unasked(Unasked::Long)));
    assert!(matches!(
        made("Bash", json!({"command": "ls"})),
        Made::Call(_)
    ));
    assert!(matches!(
        made("ExitPlanMode", json!({"plan": "Do it."})),
        Made::Nothing
    ));
    // The CLI is told why, in oso's words.
    let said = denial(Denied::Unasked(Unasked::Questions(5)));
    assert!(said.contains("it asks 5 questions, more than 4"), "{said}");
}
