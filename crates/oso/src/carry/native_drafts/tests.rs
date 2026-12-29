//! The tests of the drafts a restart carries.
//!
//! Must not depend on: a window or the file system; a state is a plain value.

use oso_core::buffer::{Buffer, BufferId, Mode, Replacement};
use oso_core::editor::Editor;
use oso_core::frame::FrameSize;
use oso_core::selection::SelectionSet;
use oso_core::window::DockSlot;
use serde_json::{Value, json};

use super::*;
use crate::carry::{self, check};

const ID: &str = "0123abcd-0000-4000-8000-000000000001";
const OTHER: &str = "0123abcd-0000-4000-8000-000000000002";

/// The words a draft holds, which no state line may quote.
const WORDS: &str = "rename the pelican module";

/// An editor with a native session's transcript, and its composer docked under it holding
/// `text`; the composer's id and the transcript's.
fn composing(text: &str) -> (Editor, BufferId, BufferId) {
    let mut editor = Editor::default();
    editor.set_frame_size(FrameSize {
        rows: 40,
        columns: 120,
    });
    let transcript = editor.add_native_session_buffer("*claude: s*");
    let mut composer = Buffer::from_text("*compose: s*", "");
    composer.set_mode(Mode::Composer);
    let composer = editor.add_buffer(composer);
    editor.set_dock(transcript, DockSlot::Composer, Some(composer));
    if !text.is_empty() {
        let edit = Replacement { range: 0..0, text };
        editor.apply_edits(composer, &[edit]).unwrap();
    }
    (editor, composer, transcript)
}

fn draft(id: &str, composer: BufferId) -> Draft {
    Draft {
        id: id.to_owned(),
        name: "s".to_owned(),
        composer,
    }
}

/// `editor`'s exported state, with `drafts` carried if the new instance takes them.
fn export(editor: &Editor, drafts: Option<&[Draft]>) -> Result<Value, String> {
    carry::export(editor, &[], None, &[], 1, None, &[], drafts, &[]).map(|(state, _)| state)
}

#[test]
fn a_draft_goes_by_its_session_with_its_text_as_an_item_and_its_point() {
    let (mut editor, composer, transcript) = composing(WORDS);
    let window = editor.dock_window(transcript, DockSlot::Composer).unwrap();
    editor.window_mut_of(window).unwrap().0.selections = SelectionSet::new(7);
    let state = export(&editor, Some(&[draft(ID, composer)])).unwrap();
    let line = state.to_string();
    assert!(!line.contains("pelican"), "{line}");
    let parsed = carry::parse(&state).unwrap();
    let [carried] = parsed.native_drafts.as_slice() else {
        panic!("one draft: {line}");
    };
    assert_eq!(
        (carried.id.as_str(), carried.name.as_str(), carried.point),
        (ID, "s", 7)
    );
    assert!(!carried.hidden);
    assert_eq!(parsed.items[carried.item], WORDS.len());
    // The composer's own entry carries nothing, and an older reader sees no text of it.
    assert!(parsed.buffers.iter().all(|entry| entry.carried.is_none()));
}

#[test]
fn a_hidden_composer_comes_back_hidden() {
    let (mut editor, composer, transcript) = composing(WORDS);
    editor.set_dock_hidden(transcript, DockSlot::Composer, true);
    let state = export(&editor, Some(&[draft(ID, composer)])).unwrap();
    assert!(carry::parse(&state).unwrap().native_drafts[0].hidden);
}

#[test]
fn a_new_instance_that_takes_no_drafts_has_a_draft_refuse_the_restart_as_before() {
    let (editor, composer, transcript) = composing(WORDS);
    for drafts in [None, Some(&[][..]), Some(&[draft(ID, transcript)][..])] {
        let refused = export(&editor, drafts).unwrap_err();
        assert!(refused.contains("*compose: s*"), "{refused}");
        assert!(refused.contains("a message not sent"), "{refused}");
        assert!(!refused.contains("pelican"), "{refused}");
    }
    assert!(export(&editor, Some(&[draft(ID, composer)])).is_ok());
}

#[test]
fn an_empty_composer_carries_no_draft_and_no_field() {
    let (editor, composer, _) = composing("");
    let state = export(&editor, Some(&[draft(ID, composer)])).unwrap();
    assert!(state.get("native_drafts").is_none());
    assert_eq!(export(&editor, None).unwrap(), state);
}

#[test]
fn a_composer_a_secret_yank_reached_refuses_the_restart() {
    let (mut editor, composer, transcript) = composing(WORDS);
    let scratch = editor.window().buffer();
    editor.kill_new("TOKEN=abc", true);
    editor.show(composer);
    editor.yank(0, false).unwrap();
    editor.show(scratch);
    assert!(editor.buffer(composer).unwrap().is_secret());
    // Docked, it is shown, which holds any restart; undocked, its own refusal says why.
    for refusal in [carry::SECRET_SHOWN, "secret text not sent"] {
        let refused = export(&editor, Some(&[draft(ID, composer)])).unwrap_err();
        assert!(refused.contains(refusal), "{refused}");
        assert!(
            !refused.contains("TOKEN") && !refused.contains("pelican"),
            "{refused}"
        );
        editor.set_dock(transcript, DockSlot::Composer, None);
    }
}

#[test]
fn the_check_counts_a_draft_as_unsaved_text_it_can_carry() {
    let (editor, _, _) = composing(WORDS);
    assert_eq!(check(&editor, false).unwrap()["unsaved"], true);
    let (editor, _, _) = composing("");
    assert_eq!(check(&editor, false).unwrap()["unsaved"], false);
}

#[test]
fn a_long_name_is_cut_at_a_character() {
    let name = "é".repeat(MAX_NAME);
    assert_eq!(cut(&name).len(), MAX_NAME);
    assert_eq!(cut("s"), "s");
}

/// A state of one draft of `text` as `entry` says, the rest of it as an empty export's.
fn state_of(entries: Value, items: &[usize]) -> Value {
    let (editor, _, _) = composing("");
    let mut state = export(&editor, None).unwrap();
    state["items"] = json!(items);
    state["native_drafts"] = entries;
    state
}

fn entry(id: &str, item: usize, point: usize) -> Value {
    json!({ "id": id, "name": "s", "item": item, "point": point, "hidden": false })
}

#[test]
fn a_draft_that_does_not_read_refuses_the_state() {
    let good = state_of(json!([entry(ID, 0, 3), entry(OTHER, 1, 0)]), &[3, 2]);
    assert_eq!(carry::parse(&good).unwrap().native_drafts.len(), 2);
    let mut no_hidden = entry(ID, 0, 0);
    no_hidden.as_object_mut().unwrap().remove("hidden");
    let mut long_name = entry(ID, 0, 0);
    long_name["name"] = json!("n".repeat(MAX_NAME + 1));
    for (entries, items) in [
        (json!({}), vec![3]),
        (json!([entry("not-an-id", 0, 0)]), vec![3]),
        (json!([entry(ID, 0, 4)]), vec![3]),
        (json!([entry(ID, 1, 0)]), vec![3]),
        (json!([entry(ID, 0, 0), entry(OTHER, 0, 0)]), vec![3]),
        (json!([entry(ID, 0, 0), entry(ID, 1, 0)]), vec![3, 3]),
        (json!([no_hidden]), vec![3]),
        (json!([long_name]), vec![3]),
        (json!(vec![entry(ID, 0, 0); MAX_DRAFTS + 1]), vec![3]),
    ] {
        let state = state_of(entries.clone(), &items);
        assert!(carry::parse(&state).is_err(), "{entries}");
    }
}
