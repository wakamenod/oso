//! Breakpoints with a condition, for an adapter that can stop by one and for one that cannot.
//!
//! Must not depend on: threads or processes; the time is made up.

use super::super::conditions::NO_CONDITION;
use super::*;

/// The breakpoints of the oldest request for some that was not answered.
fn asked(talk: &Talk) -> &Value {
    let of = (talk.sent.iter()).find(|(_, command, _)| command == "setBreakpoints");
    &of.unwrap().2["breakpoints"]
}

fn placed(talk: &Talk) -> &[Placed] {
    match talk.news.last() {
        Some(News::Placed(_, Ok(placed))) => placed,
        other => panic!("{other:?}"),
    }
}

const POINTS: [(u32, &str); 3] = [(3, "i == 5"), (5, ""), (7, "j")];

#[test]
fn a_condition_goes_along_to_an_adapter_that_can_stop_by_it() {
    let mut talk = Talk::new();
    talk.conditions("/p/a.c", &POINTS);
    talk.answer(
        "initialize",
        json!({"supportsConditionalBreakpoints": true}),
    );
    talk.event("initialized", Value::Null);
    let all =
        json!([{"line": 4, "condition": "i == 5"}, {"line": 6}, {"line": 8, "condition": "j"}]);
    assert_eq!(asked(&talk), &all);
    let told = [1, 2, 3].map(|id| json!({"id": id, "verified": true}));
    talk.answer("setBreakpoints", json!({"breakpoints": told}));
    let ids: Vec<_> = placed(&talk).iter().map(|of| of.id).collect();
    assert_eq!(ids, [Some(1), Some(2), Some(3)]);
}

#[test]
fn an_adapter_that_cannot_is_never_asked_for_the_breakpoint_without_its_condition() {
    let mut talk = Talk::new();
    talk.conditions("/p/a.c", &POINTS);
    talk.answer("initialize", json!({}));
    talk.event("initialized", Value::Null);
    assert_eq!(asked(&talk), &json!([{"line": 6}]));
    let told = json!({"breakpoints": [{"id": 2, "verified": true}, {"id": 9, "verified": true}]});
    talk.answer("setBreakpoints", told);
    let [first, plain, last] = placed(&talk) else {
        panic!("{:?}", talk.news);
    };
    assert_eq!((plain.id, plain.verified), (Some(2), true));
    for one in [first, last] {
        assert!(!one.verified && one.id.is_none());
        assert_eq!(one.words.as_deref(), Some(NO_CONDITION));
    }
    // With none left to ask for, those of before are still taken away.
    talk.conditions("/p/a.c", &POINTS[..1]);
    assert_eq!(asked(&talk), &json!([]));
    talk.answer("setBreakpoints", json!({"breakpoints": []}));
    assert_eq!(placed(&talk).len(), 1);
}
