//! An `ExitPlanMode`'s plan, which its card shows, read from the input the request carries (ADR
//! 0165, step 2e-2).
//!
//! Must not depend on: `rows`, `render` or the UI; plain functions over a parsed value.
//!
//! - It is Claude's text, untrusted, cut to [`MAX_PLAN`] bytes, which says so.

use serde_json::Value;

use super::capped;
use crate::sessions::driver::event::ask::{MAX_PLAN, Plan};

/// The plan an `ExitPlanMode`'s `input` gives.
pub fn plan(input: &Value) -> Option<Plan> {
    let plan = input.get("plan")?.as_str()?;
    let (kept, cut) = capped(plan, MAX_PLAN);
    Some(Plan {
        text: kept.to_owned(),
        cut,
    })
}
