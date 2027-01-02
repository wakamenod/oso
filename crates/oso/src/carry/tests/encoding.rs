//! An encoding that the person chose, over a restart (ADR 0384, step 8).
//!
//! Must not depend on: the app.

use oso_core::decode::Encoding;
use serde_json::{Value, json};

use super::{absolute, export, visiting};
use crate::carry::parse;

/// An encoding the person chose goes along; one that this build does not know leaves the file to say.
#[test]
fn a_chosen_encoding_is_said_and_comes_back() {
    let mut editor = visiting(&absolute("/p/a.txt"), "text");
    let id = editor.window().buffer();
    let exported = export(&editor, &[], None, None).unwrap();
    assert!(exported["buffers"][1].get("encoding").is_none());
    (editor.buffer_mut(id).unwrap()).choose_encoding(Some(Encoding::ShiftJis));
    let mut exported = export(&editor, &[], None, None).unwrap();
    assert_eq!(exported["buffers"][1]["encoding"], "shift_jis");
    let encoding = |state: &Value| parse(state).map(|state| state.buffers[1].encoding);
    assert_eq!(encoding(&exported), Ok(Some(Encoding::ShiftJis)));
    exported["buffers"][1]["encoding"] = json!("shift_jisx0213");
    assert_eq!(encoding(&exported), Ok(None));
    exported["buffers"][1]["encoding"] = json!(3);
    assert!(encoding(&exported).unwrap_err().contains("encoding"));
}
