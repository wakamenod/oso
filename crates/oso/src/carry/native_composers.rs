//! The native sessions whose composers show, which a restart shows again (ADR 0308, "Called and put
//! away, as amended"): each by its session's id, and nothing of what it holds.
//!
//! Must not depend on: `app` or `sessions`; these are values and the editor's windows.
//!
//! A session not named comes with its composer hidden, as one with a conversation opens. An oso from
//! before names none, and one from before ignores the names and shows every composer. An entry that
//! does not read is left out, never refusing the restart, and so is the field where it would not fit.

use oso_core::editor::Editor;
use oso_core::window::DockSlot;
use serde_json::{Map, Value};

use super::native_drafts::{Draft, MAX_DRAFTS};

/// Adds to the exported `state` the sessions of `composers` whose composer the person did not hide.
pub fn add(state: &mut Value, editor: &Editor, composers: &[Draft]) {
    let shown: Vec<&str> = (composers.iter())
        .filter(|composer| {
            (editor.windows())
                .filter(|window| window.buffer() == composer.composer)
                .filter_map(oso_core::window::Window::docked)
                .any(|(host, slot)| slot == DockSlot::Composer && !editor.dock_hidden(host, slot))
        })
        .map(|composer| composer.id.as_str())
        .take(MAX_DRAFTS)
        .collect();
    if shown.is_empty() {
        return;
    }
    state["native_composers"] = shown.into();
    if super::fits(state).is_err() {
        log::info!("which composers show is left out of the restart's state");
        if let Some(state) = state.as_object_mut() {
            state.remove("native_composers");
        }
    }
}

/// The sessions `state` names: none if it says none.
pub(super) fn parse(state: &Map<String, Value>) -> Vec<String> {
    let ids = state.get("native_composers").and_then(Value::as_array);
    (ids.into_iter().flatten())
        .take(MAX_DRAFTS)
        .filter_map(super::natives::session_id)
        .collect()
}

#[cfg(test)]
mod tests {
    use oso_core::buffer::{Buffer, Mode};
    use serde_json::json;

    use super::*;

    const ID: &str = "0123abcd-0000-4000-8000-000000000001";
    const OTHER: &str = "0123abcd-0000-4000-8000-000000000002";

    fn composer(editor: &mut Editor, id: &str, hidden: bool) -> Draft {
        let transcript = editor.add_native_session_buffer(format!("*claude: {id}*"));
        let mut composer = Buffer::from_text("*compose: s*", "");
        composer.set_mode(Mode::Composer);
        let composer = editor.add_buffer(composer);
        editor.set_dock(transcript, DockSlot::Composer, Some(composer));
        editor.set_dock_hidden(transcript, DockSlot::Composer, hidden);
        Draft {
            id: id.to_owned(),
            name: "s".to_owned(),
            composer,
        }
    }

    #[test]
    fn the_composers_that_show_are_named_and_no_others() {
        let mut editor = Editor::default();
        let both = [
            composer(&mut editor, ID, false),
            composer(&mut editor, OTHER, true),
        ];
        let mut state = json!({});
        add(&mut state, &editor, &both);
        assert_eq!(state, json!({ "native_composers": [ID] }));
        assert_eq!(parse(state.as_object().unwrap()), [ID]);
        let mut none = json!({});
        add(&mut none, &editor, &both[1..]);
        assert_eq!(none, json!({}));
    }

    #[test]
    fn what_does_not_read_is_left_out() {
        let parsed = |field: Value| {
            let state = json!({ "native_composers": field });
            parse(state.as_object().unwrap())
        };
        assert_eq!(parsed(json!([7, "short", null, OTHER])), [OTHER]);
        for none in [json!(null), json!({}), json!("x")] {
            assert_eq!(parsed(none), [""; 0]);
        }
        assert_eq!(parse(json!({}).as_object().unwrap()), [""; 0]);
    }
}
