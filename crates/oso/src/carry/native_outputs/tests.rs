//! The tests of the outputs a restart carries.
//!
//! Must not depend on: a window or the file system; a state is a plain value.

use oso_core::editor::Editor;
use serde_json::{Value, json};

use super::*;
use crate::carry;

const ID: &str = "0123abcd-0000-4000-8000-000000000001";

fn output(command: &str, lines: &[&str]) -> CarriedOutput {
    CarriedOutput {
        id: ID.to_owned(),
        command: command.to_owned(),
        run: lines.is_empty(),
        said: "exit 1".to_owned(),
        well: false,
        millis: 7,
        block: "It wrote: the pelican, é".to_owned(),
        lines: lines.iter().map(|line| (*line).to_owned()).collect(),
        more: true,
    }
}

/// The state that carries `outputs`, and its texts.
fn export(outputs: &[CarriedOutput]) -> Result<(Value, String), String> {
    let mut items = Vec::new();
    entries(outputs, &mut items)?;
    let editor = Editor::default();
    let (state, _) = carry::export(&editor, &[], None, &[], 1, None, &[], None, outputs)?;
    let texts = items.iter().flat_map(|item| &item.0);
    Ok((state, texts.map(ToString::to_string).collect()))
}

#[test]
fn an_output_comes_back_as_it_went_and_no_line_of_the_state_quotes_it() {
    for lines in [&["a", "", "é"][..], &[]] {
        let went = output("make pelican", lines);
        let (state, text) = export(std::slice::from_ref(&went)).unwrap();
        assert!(!state.to_string().contains("pelican"), "{state}");
        assert!(!format!("{went:?}").contains("pelican"));
        let parsed = carry::parse(&state).unwrap();
        let [came] = parsed.native_outputs.as_slice() else {
            panic!("one output: {state}");
        };
        let whole = Rope::from(text.as_str());
        let mut from = 0;
        let mut parts = Vec::new();
        for len in &came.lengths {
            parts.push(whole.slice(from..from + len));
            from += len;
        }
        assert_eq!(came.clone().with(&parts), Some(went));
    }
    let (state, _) = export(&[]).unwrap();
    assert!(state.get("native_outputs").is_none());
}

#[test]
fn an_entry_that_does_not_read_refuses_the_state() {
    let (good, _) = export(&[output("ls", &["a"])]).unwrap();
    assert!(carry::parse(&good).is_ok());
    let long = vec![1; 4 + MAX_LINES];
    for (name, value) in [
        ("id", json!("me")),
        ("item", json!(99)),
        ("lengths", json!([1, 2])),
        ("lengths", json!([1, 2, 3])),
        ("lengths", json!([u64::MAX, 1, 1])),
        ("lengths", json!(long)),
        ("well", json!(1)),
        ("millis", json!(-1)),
        ("more", json!(null)),
    ] {
        let mut state = good.clone();
        state["native_outputs"][0][name] = value;
        assert!(carry::parse(&state).is_err(), "{name}: {state}");
    }
    let mut twice = good.clone();
    let entry = good["native_outputs"][0].clone();
    twice["native_outputs"] = json!([entry.clone(), entry]);
    assert!(carry::parse(&twice).is_err(), "one item for two");
    let mut state = good;
    state["native_outputs"] = json!(7);
    assert!(carry::parse(&state).is_err());
}

#[test]
fn more_than_a_state_takes_refuse_the_restart_and_say_how_to_get_on() {
    let many = vec![output("ls", &[]); MAX_OUTPUTS + 1];
    let refused = export(&many).unwrap_err();
    assert!(refused.contains("takes one out"), "{refused}");
    assert!(export(&many[1..]).is_ok());
    let long = output(&"a".repeat(MAX_TEXT), &[]);
    let refused = export(&[long]).unwrap_err();
    assert!(refused.contains("takes it out"), "{refused}");
}

#[test]
fn how_many_stayed_behind_is_said_only_if_some_did() {
    let mut state = json!({});
    add_held(&mut state, 0);
    assert_eq!(state, json!({}));
    add_held(&mut state, 2);
    let held = |state: &Value| parse_held(state.as_object().unwrap());
    assert_eq!(held(&state), 2);
    assert_eq!(held(&json!({ "native_outputs_held": "2" })), 0);
}
