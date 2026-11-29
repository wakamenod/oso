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
//!   gives it back, and shown only when it is at most [`permission::MAX_INPUT`] bytes as JSON.
//! - An answer names only the id the CLI gave, and never carries `toolUseID`: the CLI runs an
//!   unresolved call again for an answer no request waits for that names one (its "orphaned
//!   permission" path, read in CLI 2.1.332).

#![cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "read once the stdio route is switched on (ADR 0195, S2)"
    )
)]

use serde_json::{Map, Value};

use crate::channel::protocol::permission::{self, Call};

/// The longest request id taken, in bytes: the CLI's are UUIDs.
pub const MAX_REQUEST_ID: usize = 128;

/// The key an answer never carries.
const CALL_KEY: &str = "toolUseID";

/// The tools oso has a place to ask in although the CLI marks them as needing the person
/// (`requires_user_interaction`): its questions and its plans.
const ASKED_HERE: [&str; 2] = ["AskUserQuestion", "ExitPlanMode"];

/// A `control_request` of the CLI's, read.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// A `can_use_tool` oso can ask about.
    Asked(Asked),
    /// A `can_use_tool` oso cannot read, but whose id it can: denied at once, saying `why`.
    Unreadable { request_id: String, why: String },
    /// A request of another subtype, cut to [`super::MAX_NAME`]: refused at once, as oso
    /// registers no hook, SDK server or dialog.
    Unsupported { request_id: String, subtype: String },
}

/// A `can_use_tool`: the call that would run, and what the CLI says of who may answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
    pub request_id: String,
    /// The tool, the call's id, and its input when it is at most [`permission::MAX_INPUT`]
    /// bytes as JSON: what the person is asked about.
    pub call: Call,
    /// The input whole, which an `allow` gives back.
    pub input: Value,
    /// `requires_user_interaction`: only the person answers it, never a stand-in. Anything but
    /// `false` or nothing sets it.
    pub person_only: bool,
    /// Whether the auto mode's classifier handed the call to the person
    /// (`decision_reason_type` `classifier`).
    pub classifier: bool,
}

impl Asked {
    /// Whether oso has no place to ask it in, and denies it unasked (ADR 0195, Q5 (a)): a
    /// request the CLI marks as needing the person, for a tool other than a question or a
    /// plan, that the classifier did not hand over. An `allow` would answer what oso never
    /// showed.
    pub fn unaskable(&self) -> bool {
        self.person_only && !self.classifier && !ASKED_HERE.contains(&self.call.tool_name.as_str())
    }
}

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
    call.input = permission::within(&input, permission::MAX_INPUT).then(|| input.clone());
    Some(Request::Asked(Asked {
        request_id,
        call,
        input,
        person_only: !matches!(
            body.get("requires_user_interaction"),
            None | Some(Value::Bool(false))
        ),
        classifier: body.get("decision_reason_type").and_then(Value::as_str) == Some("classifier"),
    }))
}

/// The id a `control_cancel_request` line, read into `object`, withdraws; `None` for one it
/// does not name readably.
pub fn cancel(object: &Map<String, Value>) -> Option<String> {
    id(object)
}

/// The line that answers the request `request_id` with `result`, the CLI's permission result
/// ([`permission::result`]), ending in `\n`. A `toolUseID` in it is left out; a result that is
/// no object denies.
pub fn answer(request_id: &str, result: &Value) -> String {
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
pub fn refuse(request_id: &str, why: &str) -> String {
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
