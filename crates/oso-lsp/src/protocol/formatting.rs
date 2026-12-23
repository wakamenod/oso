//! Formatting, as plain values (ADR 0192, step 5): what `initialize` says of it, what a
//! `textDocument/formatting` sends, and what its answer gives.
//!
//! Must not depend on: `server`, threads or processes; this builds and reads values, and the
//! session thread places the positions against a text.
//!
//! - Only the whole document: range formatting waits (Q12).
//! - An answer is read whole or not at all: at most [`FORMAT_EDITS_MAX`] edits and
//!   [`FORMAT_BYTES_MAX`] of new text, none with a control character other than a tab or a
//!   line feed, as a workspace edit's.

use serde_json::{Value, json};

use super::Extra;
use super::workspace_edit::{Budget, text_edits};
use crate::limits::{FORMAT_BYTES_MAX, FORMAT_EDITS_MAX};

/// What `initialize`'s result says of formatting: whether the server formats a document.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Formatting {
    pub offers: bool,
}

/// What `initialize`'s result says of formatting: none from a server that says nothing.
pub fn formatting(result: &Value) -> Formatting {
    let provider =
        (result.get("capabilities")).and_then(|caps| caps.get("documentFormattingProvider"));
    Formatting {
        offers: matches!(provider, Some(Value::Bool(true) | Value::Object(_))),
    }
}

/// `textDocument/formatting`'s parameters: the document, and its indentation, `tab_size`
/// columns made of spaces if `spaces`.
pub(crate) fn formatting_params(uri: &str, tab_size: u32, spaces: bool) -> Value {
    json!({
        "textDocument": {"uri": uri},
        "options": {"tabSize": tab_size, "insertSpaces": spaces},
    })
}

/// What a formatting answer gives: its edits in the server's order, `None` for `null`, or why
/// it cannot be applied.
pub(crate) fn formatted(result: &Value) -> Result<Option<Vec<Extra>>, &'static str> {
    if result.is_null() {
        return Ok(None);
    }
    text_edits(
        Some(result),
        &mut Budget::new(FORMAT_EDITS_MAX, FORMAT_BYTES_MAX),
    )
    .map(Some)
}

#[cfg(test)]
mod tests;
