//! The tests of the switches the state handoff carries: `electric-indent-mode` (ADR 0115),
//! `electric-pair-mode` (ADR 0218) and whether agents' restarts ask (ADR 0230).
//!
//! Must not depend on: a window or the file system; a state is a plain value.

use super::super::{export_value as export, parse};
use super::{absolute, visiting, with};
use serde_json::json;

#[test]
fn electric_indent_is_handed_over_and_a_state_without_it_keeps_it_on() {
    let mut editor = visiting(&absolute("/p/a.rs"), "fn a() {}\n");
    editor.set_electric_indent(false);
    let state = parse(&export(&editor, &[], None, None).unwrap()).unwrap();
    assert_eq!(state.electric_indent, Some(false));
    let without = with(|state| {
        state.as_object_mut().unwrap().remove("electric_indent");
    });
    assert_eq!(parse(&without).unwrap().electric_indent, None);
    let bad = with(|state| state["electric_indent"] = json!("off"));
    assert!(parse(&bad).unwrap_err().contains("electric_indent"));
}

#[test]
fn electric_pair_is_handed_over_and_a_state_without_it_keeps_it_on() {
    let mut editor = visiting(&absolute("/p/a.rs"), "fn a() {}\n");
    editor.set_electric_pair(false);
    let state = parse(&export(&editor, &[], None, None).unwrap()).unwrap();
    assert_eq!(state.electric_pair, Some(false));
    let without = with(|state| {
        state.as_object_mut().unwrap().remove("electric_pair");
    });
    assert_eq!(parse(&without).unwrap().electric_pair, None);
    let bad = with(|state| state["electric_pair"] = json!("off"));
    assert!(parse(&bad).unwrap_err().contains("electric_pair"));
}

/// Whether agents' restarts ask, and whose restart it is, never refuse a state (ADR 0230).
#[test]
fn agents_restarts_are_read_and_anything_else_is_dropped() {
    let none = with(|_| {});
    let read = parse(&none).unwrap();
    assert!(!read.agent_restarts_ask);
    assert_eq!(read.restarted_by, None);
    let asked = with(|state| state["agent_restarts"] = json!({ "ask": true, "by": "oso-2" }));
    let read = parse(&asked).unwrap();
    assert!(read.agent_restarts_ask);
    assert_eq!(read.restarted_by.as_deref(), Some("oso-2"));
    for bad in [
        json!("ask"),
        json!({ "ask": "yes", "by": 3 }),
        json!({ "ask": null, "by": "" }),
        json!({ "by": "x".repeat(256) }),
    ] {
        let state = with(|state| state["agent_restarts"] = bad.clone());
        let read = parse(&state).unwrap();
        assert!(!read.agent_restarts_ask, "{bad}");
        assert_eq!(read.restarted_by, None, "{bad}");
    }
}
