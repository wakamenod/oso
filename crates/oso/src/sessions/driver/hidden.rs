//! What oso shows of a call of `device_act` (ADR 0357, step 8): all of it but the text it types, which may
//! be a password.
//!
//! Must not depend on: a backend's lines, threads or the UI; plain functions over a parsed value.
//!
//! - It is a picture of the call, for its row, its details and the question whether it may run. What an
//!   allow gives back is the input as the agent wrote it.

use std::borrow::Cow;

use serde_json::{Map, Value};

use crate::channel::protocol::device::ACT;

/// What stands for the text.
const HIDDEN: &str = "<hidden>";
/// The input's field that has it.
const TEXT: &str = "text";

/// Whether `tool`, as a backend names it, is oso's `device_act`.
fn types(tool: &str) -> bool {
    ["mcp__oso__", "oso_"]
        .into_iter()
        .any(|channel| tool.strip_prefix(channel) == Some(ACT))
}

/// The input of a call of `tool` as it may be shown.
pub(super) fn shown<'a>(tool: &str, input: &'a Value) -> Cow<'a, Value> {
    match input {
        Value::Object(fields) if types(tool) && fields.contains_key(TEXT) => {
            Cow::Owned(Value::Object(fields_shown(tool, fields.clone())))
        }
        _ => Cow::Borrowed(input),
    }
}

/// The same of its `fields`.
pub(super) fn fields_shown(tool: &str, mut fields: Map<String, Value>) -> Map<String, Value> {
    if types(tool)
        && let Some(text) = fields.get_mut(TEXT)
    {
        *text = Value::from(HIDDEN);
    }
    fields
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn only_the_text_of_oso_s_own_act_is_hidden() {
        let input = json!({ "act": "type", "element": 4, "text": "hunter2", "enter": true });
        let hidden = json!({ "act": "type", "element": 4, "text": "<hidden>", "enter": true });
        for tool in ["mcp__oso__device_act", "oso_device_act"] {
            assert_eq!(*shown(tool, &input), hidden);
            // Whatever it is.
            let odd = json!({ "text": ["hunter2"] });
            assert_eq!(*shown(tool, &odd), json!({ "text": "<hidden>" }));
            let tap = json!({ "act": "tap", "element": 4 });
            assert_eq!(*shown(tool, &tap), tap);
        }
        for tool in [
            "mcp__other__device_act",
            "mcp__oso__browser_type",
            "device_act",
        ] {
            assert_eq!(*shown(tool, &input), input);
        }
    }
}
