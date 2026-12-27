//! What each answer to a request comes to on the CLI's input, byte for byte (ADR 0341, step 3).
//!
//! Must not depend on: the app or a process. [`written`] goes the way of `App::answer_request`
//! and the stream's writer.
//!
//! - **A step-3 change leaves the snapshot as it is.** It may change [`written`], never what is
//!   written: this is what lets a tool run.

use std::fmt::Write as _;

use oso_core::editor::Approval;
use serde_json::{Value, json};

use super::{Answer, By, replied};
use crate::channel::protocol::permission::{MAX_MESSAGE, MAX_PLAN};
use crate::sessions::driver::claude::wire;
use crate::sessions::driver::event::ask::QuestionAnswer;
use crate::sessions::native::rows::Answered;
use crate::sessions::tools::answer::{denial, denied_row};

/// The line `answer` to a call of `tool` with `input` comes to, with no `\n`.
fn written(tool: &str, input: Value, answer: Answer) -> String {
    let (reply, _, _) = replied((tool.to_owned(), input), answer);
    let line = wire::permission::answer("11111111-1111-4111-8111-111111111111", reply);
    let line = line.strip_suffix('\n').expect("its end");
    assert!(!line.contains('\n'), "one line: {line}");
    line.to_owned()
}

/// The own words that answer each question.
fn answers(given: &[(&str, &str)]) -> Answer {
    let row = |&(question, answer): &(&str, &str)| Answered {
        header: "Scope".to_owned(),
        question: question.to_owned(),
        options: vec![("Workspace".to_owned(), "Every crate".to_owned())],
        answer: answer.to_owned(),
    };
    let told = |&(question, answer): &(&str, &str)| QuestionAnswer {
        question: question.to_owned(),
        picked: Vec::new(),
        own: Some(answer.to_owned()),
    };
    let rows = given.iter().map(row).collect();
    Answer::Answers(rows, given.iter().map(told).collect())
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
        answers(&[
            ("Which \"part\"?", "Workspace, \"all\""),
            ("And?", "my own\nwords"),
        ]),
    );
    say("no answers", "AskUserQuestion", questions(), answers(&[]));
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

/// From the picks in the float to the line: a label or own words with a `, ` in them go as they are, and own
/// words follow the picks they stand beside.
#[test]
fn each_answer_from_its_picks() {
    use crate::sessions::native::request::picks::Spot;
    use crate::sessions::native::request::questions;

    let option = |label: &str| json!({ "label": label, "description": format!("About {label}") });
    let input = json!({ "questions": [
        { "question": "Where, \"exactly\"?", "header": "Where", "multiSelect": false,
            "options": [option("Linux, macOS"), option("Windows")] },
        { "question": "Which?", "header": "", "multiSelect": true,
            "options": [option("A"), option("B \"é\""), option("C")] },
    ] });
    let mut said = String::new();
    let mut say = |name: &str, picked: &[(usize, usize)], own: &[(usize, &str)]| {
        let (mut picks, _) = questions::read(Some(&input)).unwrap();
        for &(question, option) in picked {
            assert!(picks.mark(Spot::Option { question, option }) || (question, option) == (0, 0));
            let _ = picks.take();
        }
        for &(question, text) in own {
            assert!(picks.set_own(question, text));
        }
        let (rows, given) = (picks.answered(), picks.given());
        let answers = Answer::Answers(rows.expect("each has one"), given.expect("each has one"));
        let line = written("AskUserQuestion", input.clone(), answers);
        let _ = writeln!(said, "== {name}\n{line}");
    };
    say(
        "a label with a comma, and one of several",
        &[(0, 0), (1, 1)],
        &[],
    );
    say(
        "several, taken out of order",
        &[(0, 1), (1, 2), (1, 0)],
        &[],
    );
    say(
        "own words, in place of a pick and beside picks",
        &[(0, 1), (1, 1), (1, 0)],
        &[(0, "neither, \"é\"\nreally"), (1, "D, E")],
    );
    say("own words alone", &[], &[(0, "A"), (1, " mine ")]);
    insta::assert_snapshot!(said);
}
