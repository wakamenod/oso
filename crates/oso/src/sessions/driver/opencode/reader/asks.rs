//! A permission request as the person can be asked it (ADR 0341): the call, and all of what it
//! would run with, in the order it is shown.
//!
//! Must not depend on: threads or the UI; plain functions over what `acp` read.
//!
//! - Only what the request itself says counts: an input or a name that an earlier update gave may
//!   no longer hold (the author, 2026-12-23).
//! - Its input is the agent's text, untrusted, and none of it is cut. Every field is in one part,
//!   and only a shell's command, of opencode's own tool, is told from the others.
//! - oso's plugin asks about each tool that is not opencode's own, and says in the request what would run
//!   ([`Note`]): that is shown, as opencode's own word is the call as the model wrote it. A request whose note
//!   cannot be read may only be denied.

use serde_json::{Map, Value, json};

use super::calls::kind;
use crate::channel::protocol::permission;
use crate::sessions::driver::acp::ask::Ask;
use crate::sessions::driver::acp::fields::Raw;
use crate::sessions::driver::acp::tools::Piece;
use crate::sessions::driver::event::ask::{About, Asked, Part, Row, Shown};
use crate::sessions::driver::event::call::Kind;

/// The name, as of a changed file, under which oso's plugin says in a request what would run. No file has it, but a
/// call may name it: the plugin refuses each request with it that is not its own.
const NOTE: &str = "oso\0asks";
/// The longest name of a tool in a note, in bytes.
const MAX_TOOL: usize = 256;

/// What oso's plugin says of a call that it asks about.
struct Note {
    tool: String,
    input: Map<String, Value>,
    /// A script that the request's call runs calls the tool.
    script: bool,
}

impl Note {
    /// The note of `ask`, if it has one, and `Err` for one that cannot be read or is not as oso's plugin makes it.
    /// None is the plugin's unless the session is `hooked`.
    fn of(ask: &Ask, hooked: bool) -> Result<Option<Self>, ()> {
        let Some(gave) = &ask.call.gave else {
            return Ok(None);
        };
        let note = gave.read.iter().find_map(|piece| match piece {
            Piece::Diff(diff) if diff.path.text.ends_with(NOTE) => Some(diff),
            _ => None,
        });
        let Some(diff) = note else {
            return Ok(None);
        };
        // It stands alone in its request.
        if !hooked || diff.new.cut || gave.unread > 0 || gave.read.len() > 1 {
            return Err(());
        }
        Self::read(&diff.new.text).map(Some).ok_or(())
    }

    fn read(text: &str) -> Option<Self> {
        let Value::Object(mut said) = serde_json::from_str(text).ok()? else {
            return None;
        };
        let (Value::String(tool), Value::Object(input), Value::Bool(script)) = (
            said.remove("tool")?,
            said.remove("input")?,
            said.remove("script")?,
        ) else {
            return None;
        };
        let plain = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-');
        let named = (1..=MAX_TOOL).contains(&tool.len()) && tool.bytes().all(plain);
        named.then_some(Self {
            tool,
            input,
            script,
        })
    }

    /// What is shown of the call: of one in a script, the script's `code` first.
    fn parts(self, code: Vec<Part>) -> Vec<Part> {
        let added = Part::Added {
            script: self.script.then_some(self.tool),
            input: !self.input.is_empty(),
        };
        let before = if self.script { code } else { Vec::new() };
        before
            .into_iter()
            .chain([added])
            .chain(fields(&self.input))
            .collect()
    }
}

/// What `ask` asks; `None` for one with no input that can be shown whole, or with a name or a
/// call's id that a label could not show. `hooked` is whether the hook of oso's plugin is on.
pub(super) fn asked(ask: &Ask, hooked: bool) -> Option<Asked> {
    let input = ask.call.input.as_ref().and_then(Raw::value)?;
    let name = ask.call.name.as_ref().filter(|name| !name.cut)?;
    let mut named = Map::new();
    named.insert("tool_name".to_owned(), json!(name.text));
    named.insert("tool_use_id".to_owned(), json!(ask.call.id));
    named.insert("input".to_owned(), input.clone());
    let call = permission::parse(&named).ok()?;
    let kind = kind(&call.tool_name, ask.call.kind.as_ref());
    let mut parts = parts(&call.tool_name, input.as_object()?);
    if let Some(note) = Note::of(ask, hooked).ok()? {
        // It is of the request's own tool, or of one that the call's script calls.
        if !note.script && note.tool != call.tool_name {
            return None;
        }
        parts = note.parts(parts);
    }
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
    let others = fields(input)
        .filter(|part| !(told && matches!(part, Part::Field(name, _) if name == "command")));
    command.into_iter().chain(others).collect()
}

fn fields(input: &Map<String, Value>) -> impl Iterator<Item = Part> {
    (input.iter()).map(|(name, value)| Part::Field(name.clone(), shown(value)))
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
