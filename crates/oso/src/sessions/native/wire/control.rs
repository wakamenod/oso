//! The control protocol's lines, tier 2 of ADR 0165 ("The route"): the requests oso writes on a
//! native session's standard input, and what the CLI's `control_response` says of one.
//!
//! Must not depend on: `rows`, threads or the UI; plain functions over a parsed line.
//!
//! - Only `initialize`, `interrupt` (step 2c), `get_usage` (part 3a, and ADR 0208 with or
//!   without `skip_behaviors`),
//!   `set_permission_mode` (part 3b, with one of [`PermissionMode`]'s) and `remote_control`
//!   (ADR 0181, at the person's command alone) are written, and `side_question` with its cancel
//!   (ADR 0239, whose lines are `side`'s), each with an id of oso's, `oso-N`: an answer whose id
//!   is not one of these is no answer of oso's.
//! - Of an answer only its id, whether it succeeded, its error, cut to [`super::MAX_NAME`],
//!   the slash commands it lists (`commands`, step 2d), and what the status line reads (the
//!   models, the usage, part 3a, `status_line`), the permission mode `initialize` says
//!   the session is in (part 3b), whether it says Remote Control is available, what
//!   `remote_control`'s gives (ADR 0181, `remote`) and what a side question's gives (ADR 0239,
//!   `side`) are read: what `initialize` answers otherwise
//!   (the account, the agents) is not kept.
//! - A `control_response` with another id than oso's is no answer: the CLI writes back each answer
//!   oso gave one of its own requests, by the CLI's id (measured in ADR 0195's P1).
//! - A `control_request` of the CLI's is answered by `permission` (ADR 0195): a call that would
//!   ask, and an error to any other, as oso registers no hook, SDK server or dialog.

use serde_json::{Map, Value};

use super::remote::{self, Asked, Enable, Enabled};
use super::side::{self, SideAnswer};
use super::slash::{SlashCommand, commands};
use super::status_line::{Model, Usage, models, usage};
use super::usage_report::{Report, report};
use super::{string, whole};
use crate::channel::protocol::mode::PermissionMode;

/// A request oso writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    /// Written first, as the process starts.
    Initialize,
    /// Ends the turn under way, keeping the process.
    Interrupt,
    /// Asks what the session cost and how much of the rate limits is used (part 3a).
    GetUsage,
    /// Asks the same for `*usage*` (ADR 0208), with the breakdown of what spends the limits
    /// when `breakdown`: working it out costs the CLI a read of a week's transcripts.
    UsageReport { breakdown: bool },
    /// Puts the session in this permission mode (part 3b).
    SetPermissionMode(PermissionMode),
    /// Remote Control (ADR 0181): [`request`] writes only that it is turned off, before its
    /// process is ended; [`enable`] alone turns it on.
    RemoteControl,
    /// A question asked beside the conversation (ADR 0239): [`side::request`] writes it with
    /// its question and the exchanges before it; [`request`] writes one that asks nothing,
    /// which oso never sends.
    SideQuestion,
}

/// What a `control_response` says of a request.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Answer {
    /// The request's id, one of oso's.
    pub id: Option<u64>,
    /// Why it failed, cut to [`super::MAX_NAME`]; `None` when it succeeded.
    pub error: Option<String>,
    /// The slash commands it lists, as `initialize`'s does (step 2d).
    pub commands: Option<Vec<SlashCommand>>,
    /// The models it lists, as `initialize`'s does, and the usage `get_usage`'s gives
    /// (part 3a).
    pub models: Option<Vec<Model>>,
    pub usage: Option<Usage>,
    /// What `*usage*` shows of `get_usage`'s answer (ADR 0208).
    pub report: Option<Box<Report>>,
    /// The permission mode the session is in, as `initialize`'s says it (part 3b): the CLI's
    /// word, whole, or [`super::TOO_LONG`] for one longer than [`super::MAX_NAME`].
    pub mode: Option<String>,
    /// Whether Remote Control is available, as `initialize`'s says (ADR 0181).
    pub remote_available: Option<bool>,
    /// What `remote_control`'s gives of the session on claude.ai (ADR 0181).
    pub remote: Option<Box<Enabled>>,
    /// What a side question's gives (ADR 0239).
    pub side: Option<Box<SideAnswer>>,
}

/// The id of `initialize`, the first request; the others have the ids after it.
pub const INITIALIZE: u64 = 0;

/// The prefix of oso's request ids.
const PREFIX: &str = "oso-";

/// The line that writes `request` with id `id`, ending in `\n`.
pub fn request(id: u64, request: Request) -> String {
    let plain = |subtype: &str| serde_json::json!({ "subtype": subtype });
    line(
        id,
        &match request {
            Request::Initialize => plain("initialize"),
            Request::Interrupt => plain("interrupt"),
            Request::GetUsage => plain("get_usage"),
            Request::UsageReport { breakdown: true } => plain("get_usage"),
            Request::UsageReport { breakdown: false } => {
                serde_json::json!({ "subtype": "get_usage", "skip_behaviors": true })
            }
            Request::SetPermissionMode(mode) => {
                serde_json::json!({ "subtype": "set_permission_mode", "mode": mode.name() })
            }
            Request::RemoteControl => remote::request(None),
            Request::SideQuestion => side::body("", &[]),
        },
    )
}

/// The line that asks to connect the session to claude.ai as `enable` says, for the request
/// `asked`, ending in `\n` (ADR 0181).
pub fn enable(asked: &Asked, enable: &Enable<'_>) -> String {
    line(asked.id(), &remote::request(Some(enable)))
}

/// The line of a request whose body is `body`, with id `id`, ending in `\n`.
pub(super) fn line(id: u64, body: &Value) -> String {
    ended(&serde_json::json!({
        "type": "control_request",
        "request_id": request_id(id),
        "request": body,
    }))
}

/// The line that withdraws oso's request `id`, ending in `\n` (ADR 0239).
pub fn cancel(id: u64) -> String {
    ended(&serde_json::json!({
        "type": "control_cancel_request",
        "request_id": request_id(id),
    }))
}

/// `line` as one line, ending in `\n`.
fn ended(line: &Value) -> String {
    let mut line = line.to_string();
    line.push('\n');
    line
}

/// The id oso writes for its request `id`.
fn request_id(id: u64) -> String {
    format!("{PREFIX}{id}")
}

/// The request of oso's that `request_id` names, if it names one.
pub(super) fn id_of(request_id: &str) -> Option<u64> {
    request_id.strip_prefix(PREFIX)?.parse().ok()
}

/// What a `control_response` line, read into `object`, says; `None` when it holds no
/// response, or answers no request of oso's.
pub(super) fn answer(object: &Map<String, Value>) -> Option<Answer> {
    let response = object.get("response")?.as_object()?;
    let id = Some(id_of(&string(response, "request_id"))?);
    let error = match string(response, "subtype").as_str() {
        "success" => None,
        _ => Some(string(response, "error")).map(|error| match error.is_empty() {
            true => "no reason given".to_owned(),
            false => error,
        }),
    };
    let body = response.get("response").and_then(Value::as_object);
    Some(Answer {
        id,
        error,
        commands: body.and_then(commands),
        models: body.and_then(models),
        usage: body.and_then(usage),
        report: body.and_then(report).map(Box::new),
        mode: body
            .map(|body| whole(body, "current_permission_mode"))
            .filter(|mode| !mode.is_empty()),
        remote_available: body
            .and_then(|body| body.get("remote_control_available"))
            .and_then(Value::as_bool),
        remote: body.and_then(remote::enabled).map(Box::new),
        side: body.and_then(side::answer).map(Box::new),
    })
}
