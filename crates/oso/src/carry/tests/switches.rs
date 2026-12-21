//! The tests of the switches the state handoff carries: `electric-indent-mode` (ADR 0115),
//! `electric-pair-mode` (ADR 0218), the size of text zoomed to (ADR 0324) and whether agents'
//! restarts ask (ADR 0230).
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

/// Only a zoom is carried, and a size oso does not take is dropped, not refused (ADR 0324).
#[test]
fn the_size_zoomed_to_is_handed_over_and_the_configured_one_is_not_said() {
    let mut editor = visiting(&absolute("/p/a.rs"), "fn a() {}\n");
    editor.configure_text_size(150);
    let unzoomed = export(&editor, &[], None, None).unwrap();
    assert!(unzoomed.get("text_size").is_none());
    assert_eq!(parse(&unzoomed).unwrap().text_size, None);
    editor.zoom_text_by(3);
    let state = parse(&export(&editor, &[], None, None).unwrap()).unwrap();
    assert_eq!(state.text_size, Some(180));
    for bad in [json!(79), json!(321), json!(-130), json!(1e9), json!("130")] {
        let state = with(|state| state["text_size"] = bad.clone());
        assert_eq!(parse(&state).unwrap().text_size, None, "{bad}");
    }
}

/// Only a family `set-font` chose is carried, and a name oso does not take is dropped, not
/// refused (ADR 0338).
#[test]
fn the_family_chosen_is_handed_over_and_a_bad_one_dropped() {
    let mut editor = visiting(&absolute("/p/a.rs"), "fn a() {}\n");
    let unchosen = export(&editor, &[], None, None).unwrap();
    assert!(unchosen.get("font").is_none());
    assert_eq!(parse(&unchosen).unwrap().font, None);
    editor.choose_font(Some("Monaco"));
    let state = parse(&export(&editor, &[], None, None).unwrap()).unwrap();
    assert_eq!(state.font.as_deref(), Some("Monaco"));
    let long = "x".repeat(257);
    for bad in [
        json!(""),
        json!(" "),
        json!(long),
        json!("a\nb"),
        json!(12),
        json!(["Monaco"]),
    ] {
        let state = with(|state| state["font"] = bad.clone());
        assert_eq!(parse(&state).unwrap().font, None, "{bad}");
    }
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
