//! A plan's card growing to what it says, and paging past the rows there are (ADR 0180).
//!
//! Must not depend on: the app; the tests give what the call asks.

use super::{Card, Question};

#[test]
fn a_plan_grows_and_pages() {
    let plan = Card::Plan {
        plan: (0..30).map(|n| format!("step {n}\n")).collect(),
        cut: true,
    };
    let mut plan = Question::new(plan);
    assert_eq!(
        plan.shown(80, 40).rows,
        34,
        "31 rows, the cut, the title and the keys"
    );
    assert_eq!(plan.shown(80, 20).rows, 20);
    assert!(plan.turn(1));
}
