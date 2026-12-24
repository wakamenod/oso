//! An `ExitPlanMode`'s plan and the other fields beside it, which its card shows, read from the input
//! the request carries (ADR 0165, step 2e-2).
//!
//! Must not depend on: `rows`, `render` or the UI; plain functions over a parsed value.
//!
//! - It is Claude's text, untrusted, cut to [`MAX_PLAN`] bytes, which says so.
//! - An approval gives the whole input back, so every other field that holds something is read, by its
//!   name and value, and none is cut. One that holds nothing (`null`, or an empty text, list or object)
//!   is left out.

use serde_json::Value;

use super::capped;
use super::request::fields;
use crate::sessions::driver::event::ask::{MAX_PLAN, Part, Plan, Shown};
use crate::sessions::driver::event::call::MAX_INPUT;

/// The plan an `ExitPlanMode`'s `input` gives, and what it gives beside it.
pub fn plan(input: &Value) -> Option<Plan> {
    let plan = input.get("plan")?.as_str()?;
    let (kept, cut) = capped(plan, MAX_PLAN);
    Some(Plan {
        text: kept.to_owned(),
        cut,
        others: others(input),
    })
}

/// Every field of `input` but the plan that holds something, in its order.
fn others(input: &Value) -> Vec<Part> {
    let Some(input) = input.as_object() else {
        return Vec::new();
    };
    let mut left_out: Vec<&str> = (input.iter())
        .filter_map(|(name, value)| empty(value).then_some(name.as_str()))
        .collect();
    left_out.push("plan");
    let (mut others, mut room) = (Vec::new(), MAX_INPUT);
    fields(input, &left_out, &mut others, &mut room);
    for other in &mut others {
        // The card draws a tab as a space, and a line's last carriage return not at all.
        if let Part::Field(_, shown) = other
            && let Shown::Text(text) = shown
            && text.contains(|c: char| c.is_control() && c != '\n')
        {
            *shown = Shown::Json(Value::from(text.as_str()).to_string());
        }
    }
    others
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
