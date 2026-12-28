//! What a request asks, told by its tool's name (ADR 0341), what the call acts on, and what its
//! block shows of a call's input (ADR 0182), read whole from the input the request carries: what
//! runs, why, and every other field, in the order they are shown.
//!
//! Must not depend on: `rows`, `render` or the UI; plain functions over a parsed value.
//!
//! - All of it is Claude's text, untrusted, and none of it is cut: an input past
//!   [`MAX_INPUT`] as JSON, which no request carries, is not read at all.
//! - Every field is in exactly one part. One of a known name that does not hold what the tool's
//!   does (a command that is no text) is shown as any other field, as JSON.

use serde_json::{Map, Value};

use super::plan::plan;
use super::questions::questions;
use super::tools::{decode, fits, indented, kind};
use crate::sessions::driver::event::ask::{About, Acts, Named, Part, Paths, Place, Shown, Unasked};
use crate::sessions::driver::event::call::{Kind, MAX_INPUT};

/// The most line breaks of a value that is indented, as JSON.
const MAX_INDENTED: usize = 400;

/// The fields that name a file or a directory, whatever the tool.
const PATH_FIELDS: [&str; 3] = ["file_path", "path", "notebook_path"];

/// `value` as a field shows it, indented where it nests and that takes at most `room` bytes, which it
/// takes: all a call's values take less together than its input would twice.
fn shown_as(value: &Value, room: &mut usize) -> Shown {
    match value {
        // One that says what another value does is told from it.
        Value::String(text) if reads_as_json(text) => Shown::Json(value.to_string()),
        Value::String(text) => Shown::Text(text.clone()),
        Value::Array(_) | Value::Object(_) => {
            let many =
                indented(value, *room).filter(|many| many.matches('\n').count() <= MAX_INDENTED);
            *room -= many.as_ref().map_or(0, String::len);
            Shown::Json(many.unwrap_or_else(|| value.to_string()))
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => Shown::Json(value.to_string()),
    }
}

/// Whether `text` could be read as another value, as none, or without the white space it has at an
/// end.
fn reads_as_json(text: &str) -> bool {
    text.trim().len() < text.len().max(1) && !text.contains('\n')
        || serde_json::from_str::<Value>(text).is_ok()
}

/// What a request about `tool` asks with `input`, which is missing where it was too long to be shown.
pub fn about(tool: &str, input: Option<&Value>) -> About {
    match kind(tool) {
        Kind::Question => About::Questions(input.ok_or(Unasked::Large).and_then(questions)),
        Kind::Plan => About::Plan(input.and_then(plan)),
        kind => About::Call {
            kind,
            parts: input.and_then(|input| parts(tool, input)),
        },
    }
}

/// What a call of `tool` with `input` acts on: its command, and each field that names a place, a
/// path's or a search's pattern of names, Glob's `pattern` and Grep's `glob`.
pub fn acts(tool: &str, input: &Value) -> Acts {
    let text = |value: &Value| value.as_str().map(str::to_owned);
    let mut places: Vec<Place> = (PATH_FIELDS.iter())
        .filter_map(|&field| input.get(field).map(|value| Place::Path(text(value))))
        .collect();
    let names = match tool {
        "Glob" => Some("pattern"),
        "Grep" => Some("glob"),
        _ => None,
    };
    if let Some(names) = names {
        places.extend(input.get(names).map(|value| Place::Names(text(value))));
        if input.get("path").is_none() {
            places.push(Place::Path(None));
        }
    }
    Acts {
        command: (tool == "Bash")
            .then(|| input.get("command").and_then(text))
            .flatten(),
        places,
        leads: Vec::new(),
        input: decode(tool, Some(input)),
    }
}

/// The files and directories a call of `tool` with `input` names, each with the part of `about` that shows it.
pub fn paths(tool: &str, input: &Value, about: &About) -> Paths {
    let parts = match about {
        About::Call { parts, .. } => parts.as_deref(),
        _ => None,
    };
    let part = |field: &str| {
        let file = matches!(
            (tool, field),
            ("Edit" | "MultiEdit" | "Write", "file_path") | ("NotebookEdit", "notebook_path")
        );
        // The call's own fields come after those of its changes, which may have the same names.
        parts?.iter().rposition(|part| match part {
            Part::File(_) => file,
            Part::Field(name, _) => !file && name == field,
            _ => false,
        })
    };
    let named = |&field: &&str| {
        let path = input.get(field)?.as_str()?.to_owned();
        let part = part(field);
        Some(Named { path, part })
    };
    Paths {
        named: PATH_FIELDS.iter().filter_map(named).collect(),
        whole: Vec::new(),
    }
}

/// What a call of `tool` with `input` asks for, in the order it is shown; `None` for an input too
/// long to be shown, or that has no fields to name.
fn parts(tool: &str, input: &Value) -> Option<Vec<Part>> {
    let input = input.as_object().filter(|_| fits(input, MAX_INPUT))?;
    let mut room = MAX_INPUT;
    let mut parts = Vec::new();
    // The names of the fields shown.
    let mut shown: Vec<&str> = Vec::new();
    let text = |key: &str| input.get(key).and_then(Value::as_str).map(str::to_owned);
    match tool {
        "Bash" => {
            if let Some(command) = text("command") {
                parts.push(Part::Command(command));
                shown.push("command");
            }
            if let Some(why) = text("description").filter(|why| !why.is_empty()) {
                parts.push(Part::Why(why));
                shown.push("description");
            }
        }
        "Edit" | "MultiEdit" | "Write" => {
            if let Some(file) = text("file_path") {
                parts.push(Part::File(file));
                shown.push("file_path");
            }
            let edits = input.get("edits").and_then(Value::as_array);
            match (tool, edits) {
                ("Write", _) => {
                    if let Some(written) = text("content") {
                        parts.push(Part::Written(written));
                        shown.push("content");
                    }
                }
                ("MultiEdit", Some(edits)) => {
                    // None at all, or one that says nothing, is shown as any field.
                    let edits: Option<Vec<_>> = (edits.iter())
                        .map(|edit| edit.as_object().filter(|edit| !edit.is_empty()))
                        .collect();
                    let edits = edits.unwrap_or_default();
                    shown.extend((!edits.is_empty()).then_some("edits"));
                    for (at, edit) in edits.iter().enumerate() {
                        if edits.len() > 1 {
                            parts.push(Part::Nth(at + 1, edits.len()));
                        }
                        let changed = change(edit, &mut parts, &mut room);
                        fields(edit, changed, &mut parts, &mut room);
                    }
                    if matches!(parts.last(), Some(Part::Field(..))) || edits.len() > 1 {
                        parts.push(Part::Call);
                    }
                }
                ("Edit", _) => shown.extend(change(input, &mut parts, &mut room)),
                _ => {}
            }
        }
        "NotebookEdit" => {
            if let Some(file) = text("notebook_path") {
                parts.push(Part::File(file));
                shown.push("notebook_path");
            }
        }
        _ => {}
    }
    fields(input, &shown, &mut parts, &mut room);
    parts.pop_if(|last| *last == Part::Call);
    Some(parts)
}

/// Adds the change that `edit` makes to `parts`, under whether it is made everywhere, and says
/// which fields that shows.
fn change(
    edit: &Map<String, Value>,
    parts: &mut Vec<Part>,
    room: &mut usize,
) -> &'static [&'static str] {
    let text = |key: &str| edit.get(key).and_then(Value::as_str).map(str::to_owned);
    let (Some(old), Some(new)) = (text("old_string"), text("new_string")) else {
        return &[];
    };
    if let Some(all) = edit.get("replace_all") {
        parts.push(Part::Field("replace_all".to_owned(), shown_as(all, room)));
    }
    parts.push(Part::Change { old, new });
    &["old_string", "new_string", "replace_all"]
}

/// Adds every field of `input` but those `shown` to `parts`.
fn fields(input: &Map<String, Value>, shown: &[&str], parts: &mut Vec<Part>, room: &mut usize) {
    for (name, value) in input {
        if !shown.contains(&name.as_str()) {
            parts.push(Part::Field(name.clone(), shown_as(value, room)));
        }
    }
}

/// Every field of `input` but those `shown` that holds something, in its order: what a plan or a question
/// gives beside what is asked.
pub(super) fn holding(input: &Map<String, Value>, shown: &[&str], room: &mut usize) -> Vec<Part> {
    let mut left_out = shown.to_vec();
    left_out.extend((input.iter()).filter_map(|(name, value)| empty(value).then_some(&**name)));
    let mut parts = Vec::new();
    fields(input, &left_out, &mut parts, room);
    parts
}

/// Whether `value` holds nothing.
fn empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => text.is_empty(),
        Value::Array(items) => items.is_empty(),
        Value::Object(fields) => fields.is_empty(),
        Value::Bool(_) | Value::Number(_) => false,
    }
}

#[cfg(test)]
mod tests;
