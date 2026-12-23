//! What each answer to a request comes to on the CLI's input, byte for byte (ADR 0341, step 3).
//!
//! Must not depend on: the app or a process. [`written`] goes the way of `App::answer_card`,
//! `App::answer_ask` and the stream's writer.
//!
//! - **A step-3 change leaves the snapshot as it is.** It may change [`written`], never what is
//!   written: this is what lets a tool run.

use std::fmt::Write as _;

use oso_core::editor::Approval;
use serde_json::{Value, json};

use super::{Answer, By, replied};
use crate::channel::protocol::permission::{self, MAX_MESSAGE, MAX_PLAN};
use crate::sessions::driver::claude::wire;
use crate::sessions::native::rows::Answered;
use crate::sessions::tools::answer::{denial, denied_row};

/// The line `answer` to a call of `tool` with `input` comes to, with no `\n`.
fn written(tool: &str, input: Value, answer: Answer) -> String {
    let (reply, _, _) = replied(answer);
    let result = permission::result(input, tool, &reply)
        .unwrap_or_else(|()| permission::deny("Denied: oso's answer was unreadable."));
    let line = wire::permission::answer("11111111-1111-4111-8111-111111111111", &result);
    let line = line.strip_suffix('\n').expect("its end");
    assert!(!line.contains('\n'), "one line: {line}");
    line.to_owned()
}

/// The answer `answer` to the question `question`.
fn answered(question: &str, answer: &str) -> Answered {
    Answered {
        header: "Scope".to_owned(),
        question: question.to_owned(),
        options: vec![("Workspace".to_owned(), "Every crate".to_owned())],
        answer: answer.to_owned(),
    }
}

/// A shell call's input.
fn bash() -> Value {
    json!({ "command": "git push\n# \"é\"", "description": "Push it" })
}

/// Questions' input, one of them answered by the model itself, which never goes back.
fn questions() -> Value {
    json!({
        "questions": [{ "question": "Which \"part\"?" }, { "question": "And?" }],
        "answers": { "And?": "the model's" },
    })
}

/// A plan's input.
fn plan() -> Value {
    json!({ "plan": "Claude's plan.", "planFilePath": "/p.md" })
}

/// The space's orchestrator.
fn stand() -> By {
    By::Stand("fix-login".to_owned())
}

#[test]
fn each_answer() {
    // Another tool's input goes back as it came, whatever its names.
    let sly = json!({ "answers": { "Q?": "the model's" }, "mode": "auto", "plan": "x" });

    let mut said = String::new();
    let mut say = |name: &str, tool: &str, input: Value, answer: Answer| {
        let line = written(tool, input, answer);
        let _ = writeln!(said, "== {name}\n{line}");
    };
    say("allow", "Bash", bash(), Answer::Allow(By::Person));
    say(
        "allow, by the orchestrator",
        "Bash",
        bash(),
        Answer::Allow(stand()),
    );
    say(
        "allow, an input like an answer",
        "Bash",
        sly,
        Answer::Allow(By::Person),
    );
    say(
        "answers",
        "AskUserQuestion",
        questions(),
        Answer::Answers(vec![
            answered("Which \"part\"?", "Workspace, \"all\""),
            answered("And?", "my own\nwords"),
        ]),
    );
    say(
        "no answers",
        "AskUserQuestion",
        questions(),
        Answer::Answers(Vec::new()),
    );
    say(
        "allow, of questions",
        "AskUserQuestion",
        questions(),
        Answer::Allow(By::Person),
    );
    let approvals = [Approval::Manual, Approval::AcceptEdits, Approval::Auto];
    for approval in approvals {
        for edit in [None, Some("My plan.\n\"é\"")] {
            say(
                &format!("plan, {approval:?}, edited {}", edit.is_some()),
                "ExitPlanMode",
                plan(),
                Answer::Plan(edit.map(str::to_owned), approval),
            );
        }
    }
    say(
        "plan, an edit too long",
        "ExitPlanMode",
        plan(),
        Answer::Plan(Some("x".repeat(MAX_PLAN + 1)), Approval::Auto),
    );
    say(
        "deny",
        "Bash",
        bash(),
        Answer::Deny("No: \"é\"\nnot now".to_owned(), String::new(), By::Person),
    );
    say(
        "deny, by the orchestrator",
        "Bash",
        bash(),
        Answer::Deny(
            denial("fix-login", Some("run the tests first")),
            denied_row("fix-login"),
            stand(),
        ),
    );
    insta::assert_snapshot!(said);
}

/// The longest edit goes whole, and a denial's words are cut at a character's start.
#[test]
fn the_longest() {
    let edit = "é".repeat(MAX_PLAN / 2);
    let line = written(
        "ExitPlanMode",
        json!({ "plan": "Claude's." }),
        Answer::Plan(Some(edit.clone()), Approval::Manual),
    );
    assert_eq!(
        line,
        format!(
            r#"{{"response":{{"request_id":"11111111-1111-4111-8111-111111111111","response":{{"behavior":"allow","updatedInput":{{"plan":"{edit}"}}}},"subtype":"success"}},"type":"control_response"}}"#
        )
    );
    let why = format!("x{}", "é".repeat(MAX_MESSAGE));
    let line = written(
        "Bash",
        json!({}),
        Answer::Deny(why, String::new(), By::Person),
    );
    let kept = "é".repeat((MAX_MESSAGE - 1) / 2);
    assert_eq!(
        line,
        format!(
            r#"{{"response":{{"request_id":"11111111-1111-4111-8111-111111111111","response":{{"behavior":"deny","message":"x{kept}"}},"subtype":"success"}},"type":"control_response"}}"#
        )
    );
}
