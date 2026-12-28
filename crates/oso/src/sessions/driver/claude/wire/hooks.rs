//! What Claude Code gives a hook on its standard input, read for the record of a worker's commands (ADR 0352,
//! section 5; measured, CLI 2.1.358).
//!
//! Must not depend on: files, sockets, threads or the UI; a plain function over bytes.
//!
//! - **No output is kept:** of an error only the status in its first line, `Exit code N`.
//! - Of an edit nothing is kept but that there was one.

use serde_json::{Map, Value};

use super::{end, tools};
use crate::sessions::driver::event::call::Kind;
use crate::sessions::driver::event::command::{Command, End};
use crate::sessions::report::record::{MAX_DIRECTORY, MAX_ID, What};

/// The tools whose start is told, and those whose end is, as a hook's matcher has them.
pub const BEGINS: &str = "Bash";
pub const ENDS: &str = "Bash|Edit|MultiEdit|Write|NotebookEdit";

/// What the hook given `input` tells, `None` for a call of no interest. One of a command that cannot be read
/// is [`What::Unread`].
pub fn told(input: &[u8]) -> Option<What> {
    let Ok(Value::Object(mut input)) = serde_json::from_slice(input) else {
        return Some(What::Unread);
    };
    let ended = match text(&input, "hook_event_name")? {
        "PreToolUse" => None,
        "PostToolUse" => Some(ends(&mut input, false)),
        "PostToolUseFailure" => Some(ends(&mut input, true)),
        _ => return None,
    };
    match (tools::kind(text(&input, "tool_name")?), ended) {
        // One that failed may have written a part.
        (Kind::Edit, Some(_)) => Some(What::Edited),
        (Kind::Run, end) => Some(command(&input, end).unwrap_or(What::Unread)),
        _ => None,
    }
}

fn command(input: &Map<String, Value>, end: Option<End>) -> Option<What> {
    let call = text(input, "tool_use_id").filter(|id| id.len() <= MAX_ID)?;
    let command = input.get("tool_input")?.get("command")?.as_str()?;
    let directory = text(input, "cwd").filter(|directory| directory.len() <= MAX_DIRECTORY);
    Some(What::Command {
        call: call.to_owned(),
        command: Command::new(command, directory.map(str::to_owned)),
        by_subagent: input.get("agent_id").is_some_and(|id| !id.is_null()),
        end,
    })
}

fn ends(input: &mut Map<String, Value>, failed: bool) -> End {
    if input.get("is_interrupt") == Some(&Value::Bool(true)) {
        return End::NotKnown;
    }
    // The stream's reader knows the result by this name.
    let result = input.remove("tool_response").unwrap_or_default();
    let line = Map::from_iter([("tool_use_result".to_owned(), result)]);
    let error = failed.then(|| text(input, "error").unwrap_or_default());
    end::end(&line, "", error)
}

fn text<'a>(input: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    input.get(key).and_then(Value::as_str)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{BEGINS, ENDS, MAX_ID, told, tools};
    use crate::sessions::driver::event::call::Kind;
    use crate::sessions::driver::event::command::End;
    use crate::sessions::report::record::What;

    fn given(event: &str, tool: &str, more: &Value) -> Value {
        let mut input = json!({ "session_id": "s", "cwd": "/work", "hook_event_name": event, "tool_name": tool,
            "tool_input": { "command": "just test", "description": "WORDS" }, "tool_use_id": "c" });
        for (key, value) in more.as_object().unwrap() {
            input[key] = value.clone();
        }
        input
    }

    fn of(event: &str, tool: &str, more: &Value) -> Option<What> {
        told(given(event, tool, more).to_string().as_bytes())
    }

    /// The fields are as version 2.1.358 gave them.
    #[test]
    fn a_hook_of_a_command_tells_its_text_and_how_it_ended() {
        let end = |event: &str, more: Value| match of(event, "Bash", &more) {
            Some(What::Command {
                call,
                command,
                by_subagent: false,
                end,
            }) => {
                assert_eq!((call.as_str(), command.text.as_str()), ("c", "just test"));
                assert_eq!(command.directory.as_deref(), Some("/work"));
                end
            }
            other => panic!("{other:?}"),
        };
        assert_eq!(end("PreToolUse", json!({})), None);
        let went = |more: Value| end("PostToolUse", json!({ "tool_response": more }));
        assert_eq!(
            went(json!({ "stdout": "", "interrupted": false })),
            Some(End::NoError)
        );
        assert_eq!(went(json!({ "interrupted": true })), Some(End::NotKnown));
        assert_eq!(
            went(json!({ "backgroundTaskId": "b" })),
            Some(End::NotKnown)
        );
        let failed = |more: Value| end("PostToolUseFailure", more);
        let error = "Exit code 7\nOUTPUT";
        assert_eq!(
            failed(json!({ "error": error, "is_interrupt": false })),
            Some(End::Status(7))
        );
        assert_eq!(
            failed(json!({ "error": error, "is_interrupt": true })),
            Some(End::NotKnown)
        );
        assert_eq!(failed(json!({ "error": "No shell" })), Some(End::Error));
        assert_eq!(failed(json!({})), Some(End::Error));
    }

    #[test]
    fn nothing_the_command_printed_or_the_agent_said_is_told() {
        let told = of(
            "PostToolUseFailure",
            "Bash",
            &json!({ "error": "Exit code 7\nOUTPUT", "tool_response": { "stdout": "OUTPUT" } }),
        );
        let told = format!("{told:?}");
        assert!(
            !told.contains("OUTPUT") && !told.contains("WORDS"),
            "{told}"
        );
    }

    #[test]
    fn an_edit_is_told_once_and_other_calls_never() {
        for tool in ENDS.split('|').filter(|tool| *tool != "Bash") {
            assert_eq!(of("PreToolUse", tool, &json!({})), None);
            assert_eq!(of("PostToolUse", tool, &json!({})), Some(What::Edited));
            assert_eq!(
                of("PostToolUseFailure", tool, &json!({})),
                Some(What::Edited)
            );
        }
        assert_eq!(of("PostToolUse", "Read", &json!({})), None);
        assert_eq!(of("Stop", "Bash", &json!({})), None);
    }

    #[test]
    fn the_matchers_name_each_tool_that_is_read() {
        let kinds = |matcher: &str| -> Vec<Kind> { matcher.split('|').map(tools::kind).collect() };
        assert_eq!(kinds(BEGINS), [Kind::Run]);
        assert!(
            kinds(ENDS)
                .iter()
                .all(|kind| matches!(kind, Kind::Run | Kind::Edit))
        );
    }

    #[test]
    fn a_command_that_cannot_be_read_is_told_as_such() {
        let long = "c".repeat(MAX_ID + 1);
        for more in [
            json!({ "tool_input": {} }),
            json!({ "tool_use_id": null }),
            json!({ "tool_use_id": long }),
        ] {
            assert_eq!(of("PreToolUse", "Bash", &more), Some(What::Unread));
        }
        assert_eq!(told(b"{"), Some(What::Unread));
    }

    #[test]
    fn a_subagents_command_says_so() {
        let told = of("PreToolUse", "Bash", &json!({ "agent_id": "a" }));
        assert!(matches!(
            told,
            Some(What::Command {
                by_subagent: true,
                ..
            })
        ));
    }
}
