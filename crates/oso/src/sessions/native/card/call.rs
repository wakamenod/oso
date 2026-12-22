//! The card of an `ExitPlanMode` (ADR 0165, step 2e-2), from what the request carries. A
//! call and questions have no card (ADR 0182).
//!
//! Must not depend on: the app or the UI; plain functions over a call's input.

use serde_json::Value;

use super::{Card, Question};
use crate::sessions::driver::claude::wire::card as read;

/// What the card of a call of `tool` with the request's `input` asks; `None` for a plan that cannot
/// be read, and for a call that has no card.
pub fn question(tool: &str, input: Option<&Value>) -> Option<Question> {
    let card = match tool {
        "ExitPlanMode" => {
            let (plan, cut) = read::plan(input?)?;
            Card::Plan { plan, cut }
        }
        _ => return None,
    };
    Some(Question::new(card))
}
