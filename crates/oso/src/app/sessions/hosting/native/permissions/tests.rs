//! Whether a request says the same of a call as the session's stream (ADR 0165, step 2).
//!
//! Must not depend on: a window, a socket or a process; plain values stand in for the rows.

use serde_json::json;

use super::stdio::{ELSEWHERE, Gone, row_words};
use super::{Denied, STOPPED, denial, waits_for};
use crate::sessions::driver::claude::wire::request::{about, acts};
use crate::sessions::driver::claude::wire::tools::{decode, kind};
use crate::sessions::native::asks::Made;
use crate::sessions::native::request::questions::Unasked;
use crate::sessions::native::rows::{Tool, ToolState};
use crate::sessions::state::{Reason, Target};

/// Whether a request with `input` says the same of `tool` as the stream, as the driver reads both.
fn says_the_same(tool: &Tool, input: Option<&serde_json::Value>) -> bool {
    let sent = input.map(|input| acts(&tool.name, input).input);
    super::says_the_same(tool, sent.as_ref())
}

fn tool(name: &str, input: &serde_json::Value) -> Tool {
    Tool {
        id: "t".into(),
        parent: None,
        name: name.into(),
        server: None,
        kind: kind(name),
        input: decode(name, Some(input)),
        streamed: 0,
        state: ToolState::Running,
        result: None,
        progress: None,
        folded: true,
        apart: false,
        plan: None,
        approved: None,
        allowed: None,
        waiting: false,
        answered: None,
        all_images: false,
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

/// All else a call's row shows of it is the same in both.
#[test]
fn a_subagents_type_and_a_messages_addressee_must_be_the_same_too() {
    let agent = |kind: &str| json!({"description": "Look", "subagent_type": kind});
    let shown = tool("Agent", &agent("Explore"));
    assert!(says_the_same(&shown, Some(&agent("Explore"))));
    assert!(!says_the_same(&shown, Some(&agent("deployer"))));
    let message = |to: &str| json!({"a": "Hi", "to": to});
    let shown = tool("SendMessage", &message("helper"));
    assert_eq!(shown.input.text.as_deref(), Some("Hi"));
    assert!(says_the_same(&shown, Some(&message("helper"))));
    assert!(!says_the_same(&shown, Some(&message("other"))));
}

#[test]
fn a_plans_stream_carries_none_so_its_id_and_tool_match() {
    let stream = tool("ExitPlanMode", &json!({}));
    assert!(says_the_same(&stream, Some(&json!({"plan": "Do it."}))));
    assert!(!says_the_same(&stream, None));
}

/// A session waits for an answer to a question or a plan only of the tools that ask one.
#[test]
fn what_a_session_waits_for_goes_by_what_its_request_asks() {
    for (tool, reason) in [
        ("AskUserQuestion", Reason::Question),
        ("ExitPlanMode", Reason::Plan),
        ("Bash", Reason::Permission),
        ("Edit", Reason::Permission),
        ("Agent", Reason::Permission),
        ("EnterPlanMode", Reason::Permission),
        ("mcp__oso__space_status", Reason::Permission),
        ("Unheard", Reason::Permission),
    ] {
        let kind = about(tool, Some(&json!({}))).kind();
        assert_eq!(waits_for(kind), Target::NeedsInput(reason), "{tool}");
    }
}

/// What the stream's reader thread makes of a permission request of `tool` with `input`.
fn made(tool: &str, input: serde_json::Value) -> Made {
    Made::of(tool, &about(tool, Some(&input)))
}

/// Questions are read and made a block of on the stream's reader thread, or denied unasked over a
/// bound, whole or not at all: none is cut; a call and a plan have their blocks.
#[test]
fn questions_are_made_off_the_ui_thread_or_denied_unasked_over_a_bound() {
    let question = |n: usize| json!({"question": format!("Q{n}?"), "options": [{"label": "A"}]});
    let four: Vec<_> = (0..4).map(question).collect();
    let made_four = made("AskUserQuestion", json!({ "questions": four }));
    let Made::Questions(asking) = made_four else {
        panic!("{made_four:?}");
    };
    assert_eq!(asking.picks().asked().len(), 4);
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
        Made::Plan(_)
    ));
    assert!(matches!(
        made("ExitPlanMode", json!({"plan": 7})),
        Made::Nothing
    ));
    // The CLI is told why, in oso's words.
    let said = denial(Denied::Unasked(Unasked::Questions(5)));
    assert!(said.contains("it asks 5 questions, more than 4"), "{said}");
}

/// What a call's row says of a request that went unanswered here (ADR 0195, Q3 (a)): a cancel
/// while the session is marked connected was answered on claude.ai; one while oso interrupts has
/// the interrupt's own words; otherwise the CLI stopped waiting.
#[test]
fn a_cancel_says_where_it_was_answered() {
    assert_eq!(row_words(Gone::Cancelled, false, true), Some(ELSEWHERE));
    assert_eq!(row_words(Gone::Cancelled, false, false), Some(STOPPED));
    assert_eq!(row_words(Gone::Cancelled, true, true), None);
    assert_eq!(row_words(Gone::Stopped, false, true), Some(STOPPED));
    assert_eq!(row_words(Gone::Unasked, false, false), None);
    assert!(row_words(Gone::Twice, false, false).is_some_and(|words| words.contains("twice")));
}
