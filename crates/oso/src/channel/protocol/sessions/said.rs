//! What a session says to another, to the person, or asks of what another said: a message (ADR 0370), what the person
//! is told (ADR 0393) and the read of a report (ADR 0352), parsed into plain data.
//!
//! Must not depend on: sockets, threads, editor state or the sessions module, whose rules judge the words.

use serde_json::{Map, Value};

use super::{Call, MAX_NAME, flag, only, text};

pub(super) fn parse_message(params: &Map<String, Value>) -> Result<Call, String> {
    let method = "session_message";
    only(params, method, &["session", "text", "replace"])?;
    Ok(Call::Message {
        session: text(params, method, "session", MAX_NAME)?,
        // Its length and its characters are the sessions' rules to refuse, which say what to do instead.
        text: (params.get("text").and_then(Value::as_str))
            .ok_or("session_message needs \"text\"")?
            .to_owned(),
        replace: flag(params, method, "replace")?,
    })
}

pub(super) fn parse_tell(params: &Map<String, Value>) -> Result<Call, String> {
    let method = "tell_person";
    only(params, method, &["text", "outcome"])?;
    let failed = match params.get("outcome").and_then(Value::as_str) {
        Some("done") => false,
        Some("failed") => true,
        _ => return Err("tell_person's \"outcome\" is \"done\" or \"failed\"".to_owned()),
    };
    // Its length and its characters are the sessions' rules to refuse.
    let text = (params.get("text").and_then(Value::as_str)).ok_or("tell_person needs \"text\"")?;
    Ok(Call::Tell {
        text: text.to_owned(),
        failed,
    })
}

pub(super) fn parse_report_read(params: &Map<String, Value>) -> Result<Call, String> {
    let method = "session_report_read";
    only(params, method, &["session", "before"])?;
    let before = match params.get("before") {
        None | Some(Value::Null) => None,
        Some(before) => Some(before.as_u64().ok_or("\"before\" is a command's number")?),
    };
    Ok(Call::ReportRead {
        session: text(params, method, "session", MAX_NAME)?,
        before,
    })
}
