//! How a call that ran a command ended, and a task it left in the background, as Claude Code's lines say it
//! (ADR 0352, section 2; measured, CLI 2.1.358).
//!
//! Must not depend on: `rows` or `render`; plain functions over a parsed line.
//!
//! - A status is said only in an error's first line, `Exit code N`. The lines after it are output, and none of
//!   them is read.
//! - The stream says of each result by its call's id why it did not run or stopped. The transcript says it of
//!   its line, under the names [`super::transcript`] gives it here.

use serde_json::{Map, Value};

use crate::sessions::driver::event::command::End;
use crate::sessions::driver::event::session::Over;

/// How the call `id` ended, by its result's line `object`; `error` is its error's text, if it is one.
pub(super) fn end(object: &Map<String, Value>, id: &str, error: Option<&str>) -> End {
    let meta = (object.get("tool_result_meta").and_then(Value::as_array))
        .and_then(|all| all.iter().find(|one| one.get("id") == Some(&id.into())))
        .and_then(Value::as_object)
        .unwrap_or(object);
    let result = object.get("tool_use_result");
    let gave = |key: &str| result.and_then(|result| result.get(key));
    // One stopped as it ran says that it was not run, too.
    if meta.contains_key("call_ended")
        || gave("interrupted") == Some(&Value::Bool(true))
        || gave("backgroundTaskId").is_some_and(|id| !id.is_null())
    {
        return End::NotKnown;
    }
    if meta.contains_key("non_execution_kind") {
        return End::Refused;
    }
    let Some(error) = error else {
        return End::NoError;
    };
    let first = error.lines().next().unwrap_or_default();
    (first.strip_prefix("Exit code "))
        .and_then(|status| status.parse().ok())
        .map_or(End::Error, End::Status)
}

/// How the task of the line `object` ended, if the line says that it did.
pub(super) fn over(object: &Map<String, Value>) -> Option<Over> {
    let text = |key: &str| object.get(key).and_then(Value::as_str);
    (text("subtype") == Some("task_notification")).then(|| match text("status") {
        Some("completed") => Over::Done,
        Some("failed") => Over::Failed,
        _ => Over::Other,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{End, Over, end, over};

    fn of(line: &Value, error: Option<&str>) -> End {
        end(line.as_object().unwrap(), "c", error)
    }

    /// The fields are as version 2.1.358 gave them in its stream.
    #[test]
    fn a_result_says_how_its_command_ended() {
        let meta = |more: Value| {
            let mut own = json!({ "id": "c", "permission_decision": { "decision": "accept" } });
            for (key, value) in more.as_object().unwrap() {
                own[key] = value.clone();
            }
            let other = json!({ "id": "d", "non_execution_kind": "user-rejected" });
            json!({ "tool_result_meta": [other, own] })
        };
        let ran = meta(json!({}));
        for (error, expected) in [
            (None, End::NoError),
            (Some("Exit code 7"), End::Status(7)),
            (Some("Exit code 137\nout"), End::Status(137)),
            (Some("out\nExit code 7"), End::Error),
            (Some("Exit code 7 of 9"), End::Error),
            (Some("No such file"), End::Error),
            (Some(""), End::Error),
        ] {
            assert_eq!(of(&ran, error), expected, "{error:?}");
        }
        let refused = meta(json!({ "non_execution_kind": "permission-rule" }));
        assert_eq!(of(&refused, Some("No")), End::Refused);
        let stopped =
            json!({ "non_execution_kind": "user-rejected", "call_ended": "stopped_during_run" });
        assert_eq!(of(&meta(stopped), Some("Stopped")), End::NotKnown);
        for result in [
            json!({ "backgroundTaskId": "b", "interrupted": false }),
            json!({ "interrupted": true }),
        ] {
            assert_eq!(
                of(&json!({ "tool_use_result": result }), None),
                End::NotKnown
            );
        }
        let ended = json!({ "tool_use_result": { "interrupted": false, "stdout": "" } });
        assert_eq!(of(&ended, None), End::NoError);
    }

    #[test]
    fn a_task_says_how_it_ended_in_its_last_line_alone() {
        let task = |subtype: &str, status: &str| {
            let line = json!({ "type": "system", "subtype": subtype, "status": status });
            over(line.as_object().unwrap())
        };
        assert_eq!(task("task_notification", "completed"), Some(Over::Done));
        assert_eq!(task("task_notification", "failed"), Some(Over::Failed));
        assert_eq!(task("task_notification", "stopped"), Some(Over::Other));
        assert_eq!(task("task_updated", "completed"), None);
    }
}
