//! A permission request as the person can be asked it (ADR 0341): the call, and all of what it
//! would run with, in the order it is shown.
//!
//! Must not depend on: threads or the UI; plain functions over what `acp` read.
//!
//! - Only what the request itself says counts: an input or a name that an earlier update gave may
//!   no longer hold (the author, 2026-12-23).
//! - Its input is the agent's text, untrusted, and none of it is cut. Every field is in one part,
//!   and only a shell's command, of opencode's own tool, is told from the others.

use serde_json::{Map, Value, json};

use super::calls::kind;
use crate::channel::protocol::permission;
use crate::sessions::driver::acp::ask::Ask;
use crate::sessions::driver::acp::fields::Raw;
use crate::sessions::driver::event::ask::{About, Asked, Part, Row, Shown};
use crate::sessions::driver::event::call::Kind;

/// What `ask` asks; `None` for one with no input that can be shown whole, or with a name or a
/// call's id that a label could not show.
pub(super) fn asked(ask: &Ask) -> Option<Asked> {
    let input = ask.call.input.as_ref().and_then(Raw::value)?;
    let name = ask.call.name.as_ref().filter(|name| !name.cut)?;
    let mut named = Map::new();
    named.insert("tool_name".to_owned(), json!(name.text));
    named.insert("tool_use_id".to_owned(), json!(ask.call.id));
    named.insert("input".to_owned(), input.clone());
    let call = permission::parse(&named).ok()?;
    let kind = kind(&call.tool_name, ask.call.kind.as_ref());
    let parts = parts(&call.tool_name, input.as_object()?);
    Some(Asked {
        request_id: ask.id.name(),
        about: About::Call {
            kind,
            parts: Some(parts),
        },
        // Its kind may be the agent's hint, so nothing but the person may allow it (ADR 0341).
        acts: None,
        // Until the reader has its row.
        row: Row::Compared { same: false },
        call,
        input: input.clone(),
        person_only: false,
        classifier: false,
        task: None,
    })
}

/// `ask` as one the person may only deny, for a request that does not say wholly what would run;
/// `None` for one whose call has no name or id that a label could show.
pub(super) fn ungiven(ask: &Ask) -> Option<Asked> {
    let name = ask.call.name.as_ref().filter(|name| !name.cut)?;
    let mut named = Map::new();
    named.insert("tool_name".to_owned(), json!(name.text));
    named.insert("tool_use_id".to_owned(), json!(ask.call.id));
    let call = permission::parse(&named).ok()?;
    Some(Asked {
        request_id: ask.id.name(),
        about: About::Ungiven(kind(&call.tool_name, ask.call.kind.as_ref())),
        acts: None,
        // It has no input to compare.
        row: Row::Compared { same: true },
        call,
        input: Value::Null,
        person_only: false,
        classifier: false,
        task: None,
    })
}

fn parts(tool: &str, input: &Map<String, Value>) -> Vec<Part> {
    let command = (input.get("command").and_then(Value::as_str))
        .filter(|_| kind(tool, None) == Kind::Run)
        .map(|command| Part::Command(command.to_owned()));
    let told = command.is_some();
    let others = (input.iter()).filter(|(name, _)| !(told && *name == "command"));
    let fields = others.map(|(name, value)| Part::Field(name.clone(), shown(value)));
    command.into_iter().chain(fields).collect()
}

fn shown(value: &Value) -> Shown {
    match value {
        Value::String(text) if !unclear(text) => Shown::Text(text.clone()),
        _ => Shown::Json(value.to_string()),
    }
}

/// Whether `text` could be read as another value, as none, or without the white space at its end.
fn unclear(text: &str) -> bool {
    text.is_empty() || text.trim() != text || serde_json::from_str::<Value>(text).is_ok()
}
