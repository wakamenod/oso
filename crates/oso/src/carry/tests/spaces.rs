//! The tests of whether spaces are off as a state hands it over (ADR 0194): said only while
//! off, read back checked, and on in a state without it.
//!
//! Must not depend on: a window or the file system; a state is a plain value.

use serde_json::json;

use super::super::{export_value as export, parse};
use super::{absolute, visiting, with};

#[test]
fn spaces_off_is_handed_over_and_a_state_without_it_is_on() {
    let mut editor = visiting(&absolute("/p/a.rs"), "fn a() {}\n");
    let on = export(&editor, &[], None, None).unwrap();
    assert!(on.get("spaces").is_none(), "left out while on");
    assert!(!parse(&on).unwrap().spaces_off);
    editor.set_spaces_on(false);
    let off = export(&editor, &[], None, None).unwrap();
    assert_eq!(off["spaces"], "off");
    assert!(parse(&off).unwrap().spaces_off);
    assert_eq!(off["version"], super::super::STATE_VERSION);
    for bad in [json!("on"), json!(false)] {
        let bad = with(|state| state["spaces"] = bad.clone());
        assert!(parse(&bad).unwrap_err().contains("spaces"));
    }
}
