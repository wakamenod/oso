//! What the exit status of a command says of its call (ADR 0341).
//!
//! Must not depend on: `app`, threads or a process.

use serde_json::{Value, json};

use super::{call, childs, events, give, own, reader, result_of};
use crate::sessions::driver::acp::fields::MAX_RAW;
use crate::sessions::driver::event::command::{Command, End};
use crate::sessions::driver::event::{Block, Event};

/// The end of a command as opencode 2.6.7 gave it, with what it said of the exit status.
fn ended(status: &str, output: &Value) -> Value {
    call(
        "c",
        status,
        &json!({ "content": [
            { "type": "content", "content": { "type": "text", "text": "(no output)" } },
            { "type": "content", "content": { "type": "text", "text": "Exit code: 3" } },
        ], "rawOutput": output }),
    )
}

/// A command that failed is `completed` for opencode, recorded with 2.6.7.
#[test]
fn a_command_that_ends_with_another_status_than_0_is_an_error() {
    let exit = |exit: Value| json!({ "metadata": { "status": "completed", "truncated": false, "exit": exit } });
    for (status, output, error) in [
        ("completed", exit(json!(3)), true),
        ("completed", exit(json!(-1)), true),
        ("completed", exit(json!(0)), false),
        // Where none is said, or no number, the call's status decides.
        ("completed", exit(Value::Null), false),
        ("completed", exit(json!("3")), false),
        ("completed", json!({ "metadata": {} }), false),
        ("completed", json!({}), false),
        ("completed", json!("3"), false),
        ("completed", Value::Null, false),
        ("failed", exit(json!(0)), true),
        (
            "failed",
            json!({ "metadata": {}, "error": "The user declined this tool call" }),
            true,
        ),
    ] {
        let line = ended(status, &output);
        let result = result_of(&give(&mut reader(), &own(&line)));
        assert_eq!(result.error, error, "{line}");
        let result = result_of(&give(&mut reader(), &childs(&line)));
        assert_eq!(result.error, error, "a subagent's: {line}");
    }
}

/// A signal's end has no exit status, and a command that went on in the background no end yet: recorded with
/// opencode 2.6.7.
#[test]
fn a_command_that_a_signal_ended_is_an_error() {
    let end = |more: Value| {
        let mut metadata = json!({ "status": "completed", "truncated": false });
        for (name, value) in more.as_object().unwrap() {
            metadata[name] = value.clone();
        }
        json!({ "metadata": metadata })
    };
    for (output, error) in [
        (end(json!({ "signal": "SIGKILL" })), true),
        (end(json!({ "signal": "SIGTERM" })), true),
        (end(json!({ "signal": "" })), false),
        (end(json!({ "signal": null })), false),
        (end(json!({ "signal": 9 })), false),
        (
            end(json!({ "status": "running", "shellID": "sh_1", "pid": 2437 })),
            false,
        ),
    ] {
        let line = ended("completed", &output);
        let result = result_of(&give(&mut reader(), &own(&line)));
        assert_eq!(result.error, error, "{line}");
    }
}

/// A search that found nothing ended with 1, and is no error, as in a session of Claude Code's.
#[test]
fn a_search_that_finds_nothing_is_no_error() {
    let mut nth = 0;
    let mut error = |name: &str, input: Value, exit: i64| {
        nth += 1;
        let id = format!("c{nth}");
        let mut reader = reader();
        let runs =
            json!({ "name": name, "title": "grep x a", "kind": "execute", "rawInput": input });
        give(&mut reader, &own(&call(&id, "in_progress", &runs)));
        let ended = json!({ "rawOutput": { "metadata": { "exit": exit } } });
        result_of(&give(&mut reader, &own(&call(&id, "completed", &ended)))).error
    };
    let command = |command: &str| json!({ "command": command });
    assert!(!error("shell", command("grep x a"), 1));
    assert!(error("shell", command("grep x a"), 2));
    assert!(error("shell", command("just ci"), 1));
    // The command is not known: its title is the agent's words, and another tool's input is its own.
    assert!(error("shell", json!({}), 1));
    assert!(error("other", command("grep x a"), 1));
    let long = format!("grep {} a", "x".repeat(MAX_RAW));
    assert!(error("shell", command(&long), 1));
}

/// What a call's command was and how it ended, for a worker's record (ADR 0352): the shapes are opencode
/// 2.6.7's.
#[test]
fn a_command_is_given_with_its_directory_and_its_end() {
    let ran = |input: Value, status: &str, output: Value| {
        let mut reader = reader();
        let runs = json!({ "name": "shell", "title": "Run the tests", "kind": "execute", "rawInput": input });
        let gave = give(&mut reader, &own(&call("c", "in_progress", &runs)));
        let command = events(&gave).into_iter().find_map(|event| match event {
            Event::Message(message) => match message.blocks.into_iter().next() {
                Some(Block::ToolUse { input, .. }) => input.command,
                _ => None,
            },
            _ => None,
        });
        let ended = json!({ "rawOutput": output });
        let result = result_of(&give(&mut reader, &own(&call("c", status, &ended))));
        (command.map(|command| *command), result.end)
    };
    let input = json!({ "command": "just ci", "cwd": "/work" });
    let command = Command::new("just ci", Some("/work".to_owned()));
    let metadata = |metadata: Value| json!({ "metadata": metadata });
    for (status, output, end) in [
        ("completed", metadata(json!({ "exit": 0 })), End::Status(0)),
        (
            "completed",
            metadata(json!({ "exit": 101 })),
            End::Status(101),
        ),
        (
            "completed",
            metadata(json!({ "signal": "SIGKILL" })),
            End::Signal("SIGKILL".to_owned()),
        ),
        (
            "completed",
            metadata(json!({ "status": "running" })),
            End::NotKnown,
        ),
        (
            "failed",
            metadata(json!({ "interrupted": true })),
            End::NotKnown,
        ),
        ("failed", metadata(json!({})), End::Refused),
    ] {
        let expected = (Some(command.clone()), end);
        assert_eq!(ran(input.clone(), status, output), expected);
    }
    // The title is the agent's words, and never stands for a command.
    let (none, _) = ran(json!({}), "completed", metadata(json!({ "exit": 0 })));
    assert_eq!(none, None);
}
