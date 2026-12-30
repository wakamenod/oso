//! The stdio route's lines (ADR 0195): a `can_use_tool` the CLI writes when a call would ask,
//! its `control_cancel_request`, and the `control_response` oso answers either with.
//!
//! Must not depend on: `rows`, threads or the UI; plain functions over a parsed line.
//!
//! - Of a `can_use_tool` only `request_id`, `tool_name`, `tool_use_id`, `input`,
//!   `requires_user_interaction` and whether `decision_reason_type` is `classifier` are read;
//!   the CLI's words (`display_name`, `description`, `title`, the reasons) and
//!   `permission_suggestions` are not (Q4 (a)).
//! - Every id, name and call id is printable ASCII within its bound, as the bridge's
//!   `permission` takes them ([`permission::parse`]). The input is kept whole, as an `allow`
//!   gives it back, and shown only when it is at most [`permission::MAX_INPUT`] bytes as JSON, without
//!   a text for a device ([`hidden`]).
//! - Anything but `false` or nothing in `requires_user_interaction` leaves the answer to the person
//!   alone.
//! - An answer names only the id the CLI gave, and never carries `toolUseID`: the CLI runs an
//!   unresolved call again for an answer no request waits for that names one (its "orphaned
//!   permission" path, read in CLI 2.1.332).

use serde_json::{Map, Value};

use super::request::{about, acts, paths};
use crate::channel::protocol::permission;
use crate::sessions::driver::event::ask::{Asked, Reply, Request, Row, With};
use crate::sessions::driver::hidden;

/// The longest request id taken, in bytes: the CLI's are UUIDs.
pub const MAX_REQUEST_ID: usize = 128;

/// The key an answer never carries.
const CALL_KEY: &str = "toolUseID";

/// What a `control_request` line, read into `object`, asks; `None` when it has no id oso
/// can answer, as it cannot be answered at all.
pub fn request(mut object: Map<String, Value>) -> Option<Request> {
    let request_id = id(&object)?;
    let Some(Value::Object(mut body)) = object.remove("request") else {
        return Some(Request::Unreadable {
            request_id,
            why: "the request has no body".to_owned(),
        });
    };
    let subtype = super::string(&body, "subtype");
    if subtype != "can_use_tool" {
        return Some(Request::Unsupported {
            request_id,
            subtype,
        });
    }
    let input = match body.remove("input") {
        Some(input @ Value::Object(_)) => input,
        _ => {
            return Some(Request::Unreadable {
                request_id,
                why: "the call has no input".to_owned(),
            });
        }
    };
    let named: Map<String, Value> = ["tool_name", "tool_use_id"]
        .into_iter()
        .filter_map(|key| Some((key.to_owned(), body.get(key)?.clone())))
        .collect();
    let mut call = match permission::parse(&named) {
        Ok(call) => call,
        Err(why) => return Some(Request::Unreadable { request_id, why }),
    };
    call.input = permission::within(&input, permission::MAX_INPUT)
        .then(|| hidden::shown(&call.tool_name, &input).into_owned());
    let about = about(&call.tool_name, call.input.as_ref());
    let paths = (call.input.as_ref()).map(|input| paths(&call.tool_name, input, &about));
    Some(Request::Asked(Asked {
        request_id,
        about,
        acts: (call.input.as_ref()).map(|input| Box::new(acts(&call.tool_name, input))),
        paths: Box::new(paths.unwrap_or_default()),
        row: Row::ByActs,
        call,
        input,
        person_only: !matches!(
            body.get("requires_user_interaction"),
            None | Some(Value::Bool(false))
        ),
        classifier: body.get("decision_reason_type").and_then(Value::as_str) == Some("classifier"),
        passing: false,
        task: None,
    }))
}

/// The id a `control_cancel_request` line, read into `object`, withdraws; `None` for one it
/// does not name readably.
pub fn cancel(object: &Map<String, Value>) -> Option<String> {
    id(object)
}

/// The line that answers the request `request_id` with `reply`, ending in `\n`. An allow that would
/// carry what oso does not send denies.
pub fn answer(request_id: &str, reply: Reply) -> String {
    let result = match reply {
        Reply::Allow { tool, input, with } => allowed(&tool, input, with)
            .unwrap_or_else(|| permission::deny("Denied: oso's answer was unreadable.")),
        Reply::Deny(why) => permission::deny(&why),
        Reply::Refuse(why) => return refused(request_id, &why),
    };
    told(request_id, &result)
}

/// The CLI's permission result ([`permission::result`]) that lets the call of `tool` with `input`
/// run, `with` what the person gave it.
fn allowed(tool: &str, input: Value, with: With) -> Option<Value> {
    let allow = match with {
        With::Nothing => permission::allow(),
        With::Answers(answers) => {
            let joined: Vec<(String, String)> = (answers.into_iter())
                .map(|answer| (answer.question.clone(), answer.joined()))
                .collect();
            permission::allow_answering(&joined)
        }
        With::Plan { edit, mode } => permission::allow_plan(edit.as_deref(), mode)?,
    };
    permission::result(input, tool, &allow).ok()
}

/// The line that answers the request `request_id` with `result`, a permission result, ending in
/// `\n`. A `toolUseID` in it is left out; a result that is no object denies.
fn told(request_id: &str, result: &Value) -> String {
    let mut body = match result {
        Value::Object(body) => body.clone(),
        _ => match permission::deny("oso's answer was unreadable") {
            Value::Object(body) => body,
            _ => Map::new(),
        },
    };
    body.remove(CALL_KEY);
    line(serde_json::json!({
        "subtype": "success",
        "request_id": request_id,
        "response": body,
    }))
}

/// The line that refuses the request `request_id`, saying `why`, cut to
/// [`permission::MAX_MESSAGE`], ending in `\n`.
fn refused(request_id: &str, why: &str) -> String {
    let end = why.floor_char_boundary(permission::MAX_MESSAGE);
    line(serde_json::json!({
        "subtype": "error",
        "request_id": request_id,
        "error": &why[..end],
    }))
}

/// A `control_response` line of `response`, ending in `\n`.
fn line(response: Value) -> String {
    let mut line =
        serde_json::json!({ "type": "control_response", "response": response }).to_string();
    line.push('\n');
    line
}

/// `request_id`, if it is printable ASCII of at most [`MAX_REQUEST_ID`] bytes.
fn id(object: &Map<String, Value>) -> Option<String> {
    let id = object.get("request_id")?.as_str()?;
    (!id.is_empty() && id.len() <= MAX_REQUEST_ID && id.bytes().all(|byte| byte.is_ascii_graphic()))
        .then(|| id.to_owned())
}

#[cfg(test)]
mod tests;
