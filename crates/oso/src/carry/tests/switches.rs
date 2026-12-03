//! The tests of the minor modes the state handoff carries: `electric-indent-mode` (ADR 0115)
//! and `electric-pair-mode` (ADR 0218).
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
