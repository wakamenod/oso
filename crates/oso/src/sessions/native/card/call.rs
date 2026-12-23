//! The card of a plan (ADR 0165, step 2e-2), from what its request asks. A call and questions have
//! no card (ADR 0182).
//!
//! Must not depend on: the app or the UI; plain functions over a plan.

use super::{Card, Question};
use crate::sessions::driver::event::ask::Plan;

/// What the card of `plan` asks.
pub fn question(plan: &Plan) -> Question {
    Question::new(Card::Plan {
        plan: plan.text.clone(),
        cut: plan.cut,
    })
}
