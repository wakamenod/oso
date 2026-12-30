//! A permission request as the person can be asked it (ADR 0341): the call, and all of what it
//! would run with, in the order it is shown.
//!
//! Must not depend on: threads or the UI; plain functions over what `acp` read.
//!
//! - Only what the request itself says counts: an input or a name that an earlier update gave may
//!   no longer hold (the author, 2026-12-23).
//! - Its input is the agent's text, untrusted, and none of it is cut, though a text for a device is
//!   hidden ([`hidden`]). Every field is in one part,
//!   and only a shell's command, of opencode's own tool, is told from the others.
//! - oso's plugin asks about each tool that is not opencode's own, and says in the request what would run
//!   ([`Note`]): that is shown, as opencode's own word is the call as the agent wrote it. It asks so too about a
//!   call that is not as the agent wrote it, before the tool's own request, which then shows the same. A request
//!   whose note cannot be read may only be denied.
//! - It asks before opencode does about a call that a script makes, and says which one it is ([`inside`]). opencode's
//!   own request about it, which shows the script alone, is one that the plugin mostly answers ([`Asked::passing`]).

mod inside;

use serde_json::{Map, Value, json};

use super::calls::kind;
use crate::channel::protocol::permission;
use crate::sessions::driver::acp::ask::Ask;
use crate::sessions::driver::acp::fields::Raw;
use crate::sessions::driver::acp::tools::Piece;
use crate::sessions::driver::event::ask::{About, Asked, Named, Part, Paths, Row, Shown};
use crate::sessions::driver::event::call::Kind;
use crate::sessions::driver::hidden;

/// The name, as of a changed file, under which oso's plugin says in a request what would run. No file has it, but a
/// call may name it: the plugin refuses each request with it that is not its own.
const NOTE: &str = "oso\0asks";
/// The field by which each of opencode's tools names its file or directory.
const PATH: &str = "path";
/// The name of the tool that runs a script.
const EXECUTE: &str = "execute";
/// The longest name of a tool in a note, in bytes.
const MAX_TOOL: usize = 256;

/// What oso's plugin says of a call that it asks about.
struct Note {
    /// What would run.
    run: Run,
    /// A script that the request's call runs calls the tool.
    script: bool,
    /// The call is not as the agent wrote it.
    changed: bool,
    /// oso knows the tool as opencode's own.
    known: bool,
}

/// A tool, and what it would run with.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Run {
    tool: String,
    input: Map<String, Value>,
}

impl Run {
    /// Of a call that is not as the agent wrote it, what would run and then what it wrote: the tool
    /// `name` with `input`.
    fn beside(&self, name: &str, input: &Map<String, Value>) -> Vec<Part> {
        let run = Part::Changed {
            tool: (self.tool != name).then(|| self.tool.clone()),
            input: !self.input.is_empty(),
        };
        let wrote = Part::Wrote {
            input: !input.is_empty(),
        };
        let mut all = vec![run];
        all.extend(parts(&self.tool, &self.input));
        all.push(wrote);
        all.extend(parts(name, input));
        all
    }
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
        let (Value::String(tool), Value::Object(input)) =
            (said.remove("tool")?, said.remove("input")?)
        else {
            return None;
        };
        let mut is = |name: &str| said.remove(name)?.as_bool();
        let (script, changed, known) = (is("script")?, is("changed")?, is("known")?);
        let plain = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-');
        let named = (1..=MAX_TOOL).contains(&tool.len()) && tool.bytes().all(plain);
        // It says of opencode's own tools only what a change makes of them or what a script's call asks, and of a
        // script's call never a change.
        let sent = if known {
            changed != script
        } else {
            !(changed && script)
        };
        let input = hidden::fields_shown(&tool, input);
        (named && sent).then_some(Self {
            run: Run { tool, input },
            script,
            changed,
            known,
        })
    }
}

/// What oso's plugin says in `ask` would run of its call, where that is not as the agent wrote it: the call's
/// other requests are about the same.
pub(super) fn changed(ask: &Ask, hooked: bool) -> Option<Run> {
    let note = Note::of(ask, hooked).ok()??;
    (note.changed && !note.script).then_some(note.run)
}

/// What is shown of `ask`, of the tool `name` with `input` as the agent wrote it; `changed` is what would run
/// instead, where an earlier request of its call said so. `None` where it cannot be told.
fn shown_of(
    ask: &Ask,
    name: &str,
    input: &Map<String, Value>,
    changed: Option<&Run>,
    hooked: bool,
) -> Option<Vec<Part>> {
    let whole =
        |run: Option<&Run>| run.map_or_else(|| parts(name, input), |run| run.beside(name, input));
    let Some(note) = Note::of(ask, hooked).ok()? else {
        return Some(whole(changed));
    };
    let given = !note.run.input.is_empty();
    if note.script && note.known {
        (name == EXECUTE).then_some(())?;
        let mut all = inside::parts(&note.run.tool, &note.run.input)?;
        all.extend(inside::script(whole(changed)));
        return Some(all);
    }
    if note.script {
        let mut all = whole(changed);
        all.push(Part::Added {
            script: Some(note.run.tool),
            input: given,
        });
        all.extend(fields(&note.run.input));
        return Some(all);
    }
    let mut all = Vec::new();
    if !note.known {
        all.push(Part::Added {
            script: None,
            input: given || note.changed,
        });
    }
    if note.changed {
        all.extend(whole(Some(&note.run)));
    } else {
        // It is of the request's own tool.
        (note.run.tool == name).then_some(())?;
        all.extend(fields(&note.run.input));
    }
    Some(all)
}

/// What `ask` asks; `None` for one with no input that can be shown whole, or with a name or a
/// call's id that a label could not show. `changed` is what an earlier request of its call said would run.
pub(super) fn asked(ask: &Ask, changed: Option<&Run>, hooked: bool) -> Option<Asked> {
    let input = ask.call.input.as_ref().and_then(Raw::value)?;
    let name = ask.call.name.as_ref().filter(|name| !name.cut)?;
    let mut named = Map::new();
    named.insert("tool_name".to_owned(), json!(name.text));
    named.insert("tool_use_id".to_owned(), json!(ask.call.id));
    let shown = hidden::shown(&name.text, input);
    named.insert("input".to_owned(), shown.clone().into_owned());
    let call = permission::parse(&named).ok()?;
    let kind = kind(&call.tool_name, ask.call.kind.as_ref());
    let parts = shown_of(ask, &call.tool_name, shown.as_object()?, changed, hooked)?;
    Some(Asked {
        request_id: ask.id.name(),
        paths: Box::new(paths(ask, &parts)),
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
        passing: passing(ask, hooked),
        task: None,
    })
}

/// Whether oso's plugin may answer `ask` in a moment, as the person's yes was to the same: one of opencode's own
/// about a script's call.
fn passing(ask: &Ask, hooked: bool) -> bool {
    let of_script = ask
        .call
        .name
        .as_ref()
        .is_some_and(|name| name.text == EXECUTE);
    hooked && of_script && matches!(Note::of(ask, hooked), Ok(None))
}

/// The files and directories that `parts`, all that `ask` shows, name, and those the request says it is about.
fn paths(ask: &Ask, parts: &[Part]) -> Paths {
    let named = (parts.iter().enumerate()).filter_map(|(at, part)| {
        let path = match part {
            Part::Field(name, Shown::Text(path)) if name == PATH => path.clone(),
            Part::Field(name, Shown::Json(path)) if name == PATH => {
                serde_json::from_str(path).ok()?
            }
            _ => return None,
        };
        let part = Some(at);
        Some(Named { path, part })
    });
    let places = (ask.call.places.iter()).flat_map(|places| &places.read);
    Paths {
        named: named.collect(),
        whole: places.map(|place| place.path.text.clone()).collect(),
    }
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
        paths: Box::new(Paths::default()),
        // It has no input to compare.
        row: Row::Compared { same: true },
        call,
        input: Value::Null,
        person_only: false,
        classifier: false,
        passing: false,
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

/// Every field of `input`, its path first: a block shows only so many lines, and which file it is about is not
/// to be cut off by a long change.
fn fields(input: &Map<String, Value>) -> impl Iterator<Item = Part> {
    let others = input.iter().filter(|(name, _)| *name != PATH);
    (input.get_key_value(PATH).into_iter().chain(others))
        .map(|(name, value)| Part::Field(name.clone(), shown(value)))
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
