//! The method a native session's bridge asks the person's permission with (ADR 0165, step 2),
//! parsed into plain data. Only the sessions' socket answers it, and only for a native
//! session's bridge; the agent channel refuses it.
//!
//! Must not depend on: sockets, threads, editor state or the sessions module.
//!
//! - `permission`: `{"tool_name": "Bash", "tool_use_id": "toolu_…", "input": {…}}`, the call
//!   the session's `claude` asks about through its `--permission-prompt-tool`, with its input
//!   when that is at most [`MAX_INPUT`] bytes as JSON. What the person is asked about is read
//!   from the session's own stream, by the call's id; the input must say the same, and is what
//!   `?` shows whole, as it is what runs.
//! - The reply is `{"behavior": "allow"}` or `{"behavior": "deny", "message": "…"}`; the
//!   bridge gives the CLI the call's own input back with an `allow`. An `AskUserQuestion`'s
//!   `allow` carries `"answers": {QUESTION: ANSWER}` too, which the bridge puts in that input
//!   (step 2e-2). An `ExitPlanMode`'s may carry `"plan"`, the person's edit, which the bridge
//!   puts in the input in place of Claude's, and `"mode"`, one of [`AFTER_PLAN`], which it
//!   gives the CLI as the session's mode after the plan (part 3d).
//! - [`result`] turns a reply into what the CLI is given, the bridge's tool result and the
//!   stdio route's answer alike (ADR 0195).

use serde_json::{Map, Value};

use super::mode::PermissionMode;
use super::short;

/// The longest tool name taken, in bytes: an MCP tool's is `mcp__SERVER__TOOL`.
pub const MAX_TOOL_NAME: usize = 256;

/// The longest call id taken, in bytes: the API's are about 30.
pub const MAX_CALL_ID: usize = 128;

/// The longest message a denial gives the CLI, in bytes.
pub const MAX_MESSAGE: usize = 4096;

/// The longest input sent, as JSON, in bytes: as much as a native session's rows read of a
/// call's input.
pub const MAX_INPUT: usize = 64 << 10;

/// The longest edited plan an approval carries, in bytes: as much of a plan as a card keeps.
pub const MAX_PLAN: usize = 64 << 10;

/// The modes an approved plan may leave the session in, besides the CLI's own `default`
/// (part 3d): only these are ever sent with one, and none lets calls run unchecked.
pub const AFTER_PLAN: [PermissionMode; 2] = [PermissionMode::AcceptEdits, PermissionMode::Auto];

/// A call a session's `claude` asks permission for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub tool_name: String,
    pub tool_use_id: String,
    /// Its input, if it was at most [`MAX_INPUT`] bytes as JSON.
    pub input: Option<Value>,
}

/// The parameters of `permission`. A name or an id holds only printable ASCII, so neither can
/// carry what a terminal or a label would read as anything else.
pub fn parse(params: &Map<String, Value>) -> Result<Call, String> {
    let names = ["tool_name", "tool_use_id", "input"];
    if let Some(other) = params.keys().find(|key| !names.contains(&key.as_str())) {
        return Err(format!("permission takes no parameter {:?}", short(other)));
    }
    let text = |key: &str, max: usize| match params.get(key) {
        Some(Value::String(text))
            if !text.is_empty() && text.len() <= max && text.bytes().all(printable) =>
        {
            Ok(text.clone())
        }
        _ => Err(format!(
            "permission needs \"{key}\": printable ASCII of at most {max} bytes"
        )),
    };
    let input = match params.get("input") {
        None | Some(Value::Null) => None,
        Some(input @ Value::Object(_)) if within(input, MAX_INPUT) => Some(input.clone()),
        Some(_) => {
            return Err(format!(
                "permission's \"input\" is an object of at most {MAX_INPUT} bytes as JSON"
            ));
        }
    };
    Ok(Call {
        tool_name: text("tool_name", MAX_TOOL_NAME)?,
        tool_use_id: text("tool_use_id", MAX_CALL_ID)?,
        input,
    })
}

/// Whether `value` is at most `max` bytes as JSON, measured by a writer that stops there.
pub fn within(value: &Value, max: usize) -> bool {
    struct Counter(usize);
    impl std::io::Write for Counter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 = (self.0.checked_sub(bytes.len())).ok_or(std::io::ErrorKind::FileTooLarge)?;
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    serde_json::to_writer(Counter(max), value).is_ok()
}

/// Whether `byte` is printable ASCII, a space excluded.
fn printable(byte: u8) -> bool {
    byte.is_ascii_graphic()
}

/// The reply that lets the call run.
pub fn allow() -> Value {
    serde_json::json!({ "behavior": "allow" })
}

/// The reply that lets an `AskUserQuestion` run with the person's `answers`, each a question
/// and its answer, which the bridge gives the CLI in the call's `updatedInput` (step 2e-2).
pub fn allow_answering(answers: &[(String, String)]) -> Value {
    let answers: Map<String, Value> = (answers.iter())
        .map(|(question, answer)| (question.clone(), Value::String(answer.clone())))
        .collect();
    serde_json::json!({ "behavior": "allow", "answers": answers })
}

/// The answers an `allow` carries for an `AskUserQuestion`, if it carries any: each a string.
pub fn answers(reply: &Value) -> Option<Map<String, Value>> {
    let answers = reply.get("answers")?.as_object()?;
    answers
        .values()
        .all(Value::is_string)
        .then(|| answers.clone())
}

/// The reply that approves an `ExitPlanMode` (part 3d): with `plan`, the person's edit of it,
/// and with `mode`, the session's mode after it, if it is one of [`AFTER_PLAN`]. `None` for an
/// edit over [`MAX_PLAN`] bytes, which is never cut: the plan approved is the one the person
/// saw.
pub fn allow_plan(plan: Option<&str>, mode: Option<PermissionMode>) -> Option<Value> {
    let mut reply = allow();
    if let Some(plan) = plan {
        if plan.len() > MAX_PLAN {
            return None;
        }
        reply["plan"] = Value::String(plan.to_owned());
    }
    if let Some(mode) = mode.filter(|mode| AFTER_PLAN.contains(mode)) {
        reply["mode"] = Value::String(mode.name().to_owned());
    }
    Some(reply)
}

/// What an `allow` of an `ExitPlanMode` carries: the person's edit of the plan, if any, and the
/// session's mode after it, if any; `Err` if either is there but is not one oso sends, a string
/// of at most [`MAX_PLAN`] bytes and one of [`AFTER_PLAN`].
pub fn plan_answer(reply: &Value) -> Result<(Option<String>, Option<PermissionMode>), ()> {
    let plan = match reply.get("plan") {
        None => None,
        Some(Value::String(plan)) if plan.len() <= MAX_PLAN => Some(plan.clone()),
        Some(_) => return Err(()),
    };
    let mode = match reply.get("mode") {
        None => None,
        Some(Value::String(name)) => {
            let mode = PermissionMode::named(name).filter(|mode| AFTER_PLAN.contains(mode));
            Some(mode.ok_or(())?)
        }
        Some(_) => return Err(()),
    };
    Ok((plan, mode))
}

/// What the CLI is given for oso's `reply` about a call of `tool_name` with `input`, its
/// permission result, on either route (ADR 0165, step 2; ADR 0195): an `allow` gives the
/// call's own input back as `updatedInput`, an `AskUserQuestion`'s with the person's answers
/// only (step 2e-2) and no `annotations`, an `ExitPlanMode`'s with the person's edit of the plan, and the session's
/// mode after it as a `setMode` (part 3d); a `deny` gives its message. Nothing else ever sets
/// a mode, and no result names a call (`toolUseID`). `Err` for a reply that is neither, or a
/// plan's that carries an edit or a mode oso does not send: the caller denies.
pub fn result(mut input: Value, tool_name: &str, reply: &Value) -> Result<Value, ()> {
    match reply.get("behavior").and_then(Value::as_str) {
        Some("allow") if tool_name == "ExitPlanMode" => {
            let (plan, mode) = plan_answer(reply)?;
            if let (Some(plan), Some(object)) = (plan, input.as_object_mut()) {
                object.insert("plan".to_owned(), Value::String(plan));
            }
            let mut allowed = serde_json::json!({ "behavior": "allow", "updatedInput": input });
            if let Some(mode) = mode {
                allowed["updatedPermissions"] = serde_json::json!([{
                    "type": "setMode",
                    "mode": mode.name(),
                    "destination": "session",
                }]);
            }
            Ok(allowed)
        }
        Some("allow") => {
            if tool_name == "AskUserQuestion"
                && let Some(object) = input.as_object_mut()
            {
                // Only the person's: answers the model put in its own input never pass, nor notes on
                // them, which oso takes none of.
                object.remove("annotations");
                match answers(reply) {
                    Some(answers) => object.insert("answers".to_owned(), Value::Object(answers)),
                    None => object.remove("answers"),
                };
            }
            Ok(serde_json::json!({ "behavior": "allow", "updatedInput": input }))
        }
        Some("deny") => Ok(deny(
            reply.get("message").and_then(Value::as_str).unwrap_or(""),
        )),
        _ => Err(()),
    }
}

/// The reply that refuses the call, telling the CLI `message`, cut to [`MAX_MESSAGE`] bytes.
pub fn deny(message: &str) -> Value {
    let end = message.floor_char_boundary(MAX_MESSAGE);
    serde_json::json!({ "behavior": "deny", "message": &message[..end] })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn params(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap()
    }

    #[test]
    fn a_call_names_its_tool_and_id() {
        let call = parse(&params(
            json!({"tool_name": "Bash", "tool_use_id": "toolu_01"}),
        ));
        assert_eq!(
            call,
            Ok(Call {
                tool_name: "Bash".into(),
                tool_use_id: "toolu_01".into(),
                input: None,
            })
        );
    }

    #[test]
    fn an_input_is_kept_up_to_its_bound() {
        let input = json!({"command": "ls"});
        let call = parse(&params(
            json!({"tool_name": "Bash", "tool_use_id": "t", "input": input}),
        ));
        assert_eq!(call.unwrap().input, Some(input));
        assert!(
            within(&json!({"c": "x".repeat(10)}), 18) && !within(&json!({"c": "x".repeat(10)}), 17)
        );
    }

    #[test]
    fn anything_else_is_refused() {
        let bad = [
            json!({"tool_name": "Bash"}),
            json!({"tool_name": "Bash", "tool_use_id": "toolu_01", "input": []}),
            json!({"tool_name": "Bash", "tool_use_id": "toolu_01", "input": {"c": "x".repeat(MAX_INPUT)}}),
            json!({"tool_name": "Bash", "tool_use_id": "toolu_01", "other": {}}),
            json!({"tool_name": "Ba sh", "tool_use_id": "toolu_01"}),
            json!({"tool_name": "Bash\u{1b}[2J", "tool_use_id": "toolu_01"}),
            json!({"tool_name": "Bash", "tool_use_id": ""}),
            json!({"tool_name": "Bash", "tool_use_id": 7}),
            json!({"tool_name": "Bash", "tool_use_id": "x".repeat(MAX_CALL_ID + 1)}),
            json!({"tool_name": "é", "tool_use_id": "toolu_01"}),
        ];
        for params_ in bad {
            assert!(parse(&params(params_.clone())).is_err(), "{params_}");
        }
    }

    #[test]
    fn a_plans_approval_carries_only_an_edit_and_a_mode_oso_sends() {
        let reply = allow_plan(Some("Do it."), Some(PermissionMode::AcceptEdits)).unwrap();
        assert_eq!(
            reply,
            json!({"behavior": "allow", "plan": "Do it.", "mode": "acceptEdits"})
        );
        assert_eq!(
            plan_answer(&reply),
            Ok((Some("Do it.".into()), Some(PermissionMode::AcceptEdits)))
        );
        assert_eq!(allow_plan(None, None), Some(allow()));
        for mode in [PermissionMode::Default, PermissionMode::Plan] {
            assert_eq!(allow_plan(None, Some(mode)), Some(allow()), "{mode:?}");
        }
        assert_eq!(plan_answer(&allow()), Ok((None, None)));
        assert_eq!(
            plan_answer(&allow_plan(None, Some(PermissionMode::Auto)).unwrap()),
            Ok((None, Some(PermissionMode::Auto)))
        );
        // An edit past the bound is never cut and sent, nor taken.
        let long = "x".repeat(MAX_PLAN + 1);
        assert_eq!(allow_plan(Some(&long), None), None);
        for bad in [
            json!({"behavior": "allow", "plan": long}),
            json!({"behavior": "allow", "plan": 7}),
            json!({"behavior": "allow", "mode": "bypassPermissions"}),
            json!({"behavior": "allow", "mode": "dontAsk"}),
            json!({"behavior": "allow", "mode": "default"}),
            json!({"behavior": "allow", "mode": "plan"}),
            json!({"behavior": "allow", "mode": ["auto"]}),
        ] {
            assert_eq!(plan_answer(&bad), Err(()), "{bad}");
        }
    }

    #[test]
    fn an_allow_gives_the_cli_its_own_input_back() {
        let input = json!({"command": "ls"});
        assert_eq!(
            result(input.clone(), "Bash", &allow()),
            Ok(json!({"behavior": "allow", "updatedInput": input}))
        );
        // Answers and a plan's parts change no other tool's input.
        let reply =
            json!({"behavior": "allow", "answers": {"Q?": "A"}, "plan": "x", "mode": "auto"});
        assert_eq!(
            result(input.clone(), "Bash", &reply),
            Ok(json!({"behavior": "allow", "updatedInput": input}))
        );
    }

    #[test]
    fn a_questions_allow_carries_the_persons_answers_only() {
        let input = json!({"questions": [{"question": "Q?"}], "answers": {"Q?": "the model's"}});
        let asked = json!({"questions": [{"question": "Q?"}]});
        assert_eq!(
            result(
                input.clone(),
                "AskUserQuestion",
                &allow_answering(&[("Q?".into(), "A".into())])
            ),
            Ok(json!({"behavior": "allow", "updatedInput": {
                "questions": [{"question": "Q?"}], "answers": {"Q?": "A"},
            }}))
        );
        for reply in [allow(), json!({"behavior": "allow", "answers": {"Q?": 1}})] {
            assert_eq!(
                result(input.clone(), "AskUserQuestion", &reply),
                Ok(json!({"behavior": "allow", "updatedInput": asked})),
                "{reply}"
            );
        }
    }

    /// Notes on the answers are the person's as the answers are, and oso takes none: the model's own never
    /// pass. Another call's field of that name is its own.
    #[test]
    fn the_models_own_notes_on_the_answers_never_pass() {
        let input = json!({"questions": [], "annotations": {"Q?": {"notes": "n"}}, "more": 1});
        for reply in [allow(), allow_answering(&[("Q?".into(), "A".into())])] {
            let allowed = result(input.clone(), "AskUserQuestion", &reply).unwrap();
            assert_eq!(allowed["updatedInput"].get("annotations"), None, "{reply}");
            assert_eq!(allowed["updatedInput"]["more"], 1);
        }
        let other = result(input.clone(), "Bash", &allow()).unwrap();
        assert_eq!(other["updatedInput"], input);
    }

    #[test]
    fn a_plans_allow_takes_the_persons_edit_and_mode() {
        let input = json!({"plan": "Write hello.txt", "planFilePath": "/p/plan.md"});
        assert_eq!(
            result(input.clone(), "ExitPlanMode", &allow()),
            Ok(json!({"behavior": "allow", "updatedInput": input}))
        );
        let reply = allow_plan(Some("Write pelican.txt"), Some(PermissionMode::AcceptEdits));
        assert_eq!(
            result(input.clone(), "ExitPlanMode", &reply.unwrap()),
            Ok(json!({
                "behavior": "allow",
                "updatedInput": {"plan": "Write pelican.txt", "planFilePath": "/p/plan.md"},
                "updatedPermissions": [
                    {"type": "setMode", "mode": "acceptEdits", "destination": "session"},
                ],
            }))
        );
        let unread = json!({"behavior": "allow", "mode": "bypassPermissions"});
        assert_eq!(result(input, "ExitPlanMode", &unread), Err(()));
    }

    #[test]
    fn a_deny_gives_its_message_and_anything_else_is_unread() {
        assert_eq!(
            result(json!({}), "Bash", &deny("no")),
            Ok(json!({"behavior": "deny", "message": "no"}))
        );
        assert_eq!(
            result(json!({}), "Bash", &json!({"behavior": "deny"})),
            Ok(json!({"behavior": "deny", "message": ""}))
        );
        for reply in [json!({"behavior": "maybe"}), json!({}), json!("allow")] {
            assert_eq!(result(json!({}), "Bash", &reply), Err(()), "{reply}");
        }
        // No result names a call.
        let named = json!({"behavior": "allow", "toolUseID": "toolu_1"});
        let given = result(json!({}), "Bash", &named).unwrap();
        assert!(given.get("toolUseID").is_none(), "{given}");
    }

    #[test]
    fn a_denial_is_cut_at_a_character() {
        let long = "é".repeat(MAX_MESSAGE);
        let message = deny(&long)["message"].as_str().unwrap().to_owned();
        assert!(message.len() <= MAX_MESSAGE);
        assert!(long.starts_with(&message));
        assert_eq!(allow(), json!({"behavior": "allow"}));
    }
}
