//! Inlay hints, as plain values (ADR 0369): what `initialize` says of them, what a
//! `textDocument/inlayHint` sends, and what its answer gives.
//!
//! Must not depend on: `server`, threads or processes; this builds and reads values, and the
//! session thread places the positions against a text.
//!
//! - Only a type's hint and a parameter's name are kept, and only in the lines asked about: a
//!   server may answer about the whole file. The first [`HINTS_MAX`] of those are kept, in the
//!   server's order, and the rest are not read.
//! - A label is cut and cleaned here: no control, bidirectional control or invisible character
//!   leaves this module, and at most [`HINT_CELLS_MAX`] cells do, with its blanks beside them.
//! - Its tooltip, links, commands, edits and data are not read.
//! - No `Debug` here prints a label: it may quote any file.

use std::fmt;

use oso_core::display_map::cell::is_invisible;
use oso_core::display_map::{Clusters, MAX_HINT_BYTES};
use serde_json::{Value, json};

use crate::json::{array, integer, string, uinteger};
use crate::limits::{HINT_CELLS_MAX, HINT_PARTS_MAX, HINTS_MAX, LABEL_BYTES_MAX};
use crate::position::Position;

/// The kinds shown: a type's hint and a parameter's name. A label of no kind says neither.
const KINDS: [i32; 2] = [1, 2];

/// What rust-analyzer writes for a type it could not infer.
const UNKNOWN: &str = "{unknown}";

/// The end of a label that was cut.
const CUT: &str = "…";

/// What `initialize`'s result says of inlay hints: whether the server gives them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Hinting {
    pub(crate) offers: bool,
}

/// What `initialize`'s result says of inlay hints: none from a server that says nothing.
/// `inlayHintProvider` is `true`, or its options, with or without registration's.
pub(crate) fn hinting(result: &Value) -> Hinting {
    let provider = (result.get("capabilities")).and_then(|caps| caps.get("inlayHintProvider"));
    Hinting {
        offers: matches!(provider, Some(Value::Bool(true) | Value::Object(_))),
    }
}

/// `textDocument/inlayHint`'s parameters: the document, and the range asked about.
pub(crate) fn hint_params(uri: &str, start: Position, end: Position) -> Value {
    let place = |at: Position| json!({"line": at.line, "character": at.character});
    json!({
        "textDocument": {"uri": uri},
        "range": {"start": place(start), "end": place(end)},
    })
}

/// A hint an answer gave: where, and its label, cut and cleaned, its blank cells included.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Given {
    pub(crate) at: Position,
    pub(crate) text: String,
}

impl fmt::Debug for Given {
    /// Leaves out the label (see the module docs).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        (f.debug_struct("Given").field("at", &self.at)).finish_non_exhaustive()
    }
}

/// The hints of an answer to an ask about `start` to `end`, in the server's order: none for
/// `null`.
///
/// # Errors
///
/// Why there are none, for an answer that is neither `null` nor a list.
pub(crate) fn given(
    result: &Value,
    (start, end): (Position, Position),
) -> Result<Vec<Given>, &'static str> {
    if result.is_null() {
        return Ok(Vec::new());
    }
    let hints = result.as_array().ok_or("its inlay hints are not a list")?;
    // An end at a line's start leaves that line out.
    let beyond = if end.character == 0 && end.line > start.line {
        end.line
    } else {
        end.line.saturating_add(1)
    };
    // The place is looked at before the count: a server that answers about the whole file would
    // else use the count up before the lines asked about.
    Ok(hints
        .iter()
        .filter_map(|hint| {
            let at = kind_at(hint)?;
            (start.line..beyond).contains(&at.line).then_some(())?;
            let text = text(hint)?;
            Some(Given { at, text })
        })
        .take(HINTS_MAX)
        .collect())
}

/// Where `hint` is, if it is of the [`KINDS`] shown.
fn kind_at(hint: &Value) -> Option<Position> {
    (hint.get("kind").and_then(integer)).filter(|kind| KINDS.contains(kind))?;
    let at = hint.get("position")?;
    Some(Position::new(
        uinteger(at.get("line")?)?,
        uinteger(at.get("character")?)?,
    ))
}

/// What `hint` shows, with the blank cell the server asks for on each side; `None` for a label
/// that says nothing.
fn text(hint: &Value) -> Option<String> {
    let label = shown(&label(hint.get("label")?)?)?;
    let pads = |side: &str| hint.get(side).and_then(Value::as_bool) == Some(true);
    let blank = |side: &str| if pads(side) { " " } else { "" };
    Some(format!(
        "{}{label}{}",
        blank("paddingLeft"),
        blank("paddingRight")
    ))
}

/// The label as the server wrote it: a string, or its first [`HINT_PARTS_MAX`] parts joined, cut
/// to [`LABEL_BYTES_MAX`].
fn label(value: &Value) -> Option<String> {
    if let Some(whole) = string(value, LABEL_BYTES_MAX) {
        return Some(whole.to_owned());
    }
    let mut label = String::new();
    for part in array(value, HINT_PARTS_MAX)? {
        label.push_str(string(part.get("value")?, LABEL_BYTES_MAX - label.len())?);
    }
    Some(label)
}

/// `label` as it is shown: its controls and line breaks as spaces, its bidirectional controls and
/// invisible characters gone, and cut. `None` for one that is blank or of a type not known.
fn shown(label: &str) -> Option<String> {
    if label.contains(UNKNOWN) {
        return None;
    }
    let mut text: String = (label.chars())
        // A line's end first: two of the separators are invisible characters too.
        .map(|c| match c {
            '\u{2028}' | '\u{2029}' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .filter(|&c| !is_invisible(c))
        .collect();
    if text.trim().is_empty() {
        return None;
    }
    // Where it is cut if it is too long, and how long it is. The bytes are bounded too, for
    // clusters of many combining marks, with room for the blanks.
    let (mut cells, mut kept) = (0, 0);
    let bytes_max = MAX_HINT_BYTES - 2;
    for (start, cluster, _, width) in Clusters::new(&text) {
        cells += width;
        let end = start + cluster.len();
        if cells > HINT_CELLS_MAX || end > bytes_max {
            text.truncate(kept);
            text.push_str(CUT);
            break;
        }
        if cells < HINT_CELLS_MAX && end + CUT.len() <= bytes_max {
            kept = end;
        }
    }
    Some(text)
}

#[cfg(test)]
mod tests;
