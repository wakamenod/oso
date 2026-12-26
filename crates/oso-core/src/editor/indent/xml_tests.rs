//! Tests of the keys in XML (ADR 0362): `TAB` and `indent-region` by its rules, `RET` between a start
//! tag and its end tag, and a typed `</`.
//!
//! Must not depend on: `command` or `keymap`; the dispatcher's calls are written out here.

use super::languages_tests::{editor_with, ret};
use super::tests::{LIMIT, command, marked};
use crate::buffer::Mode;
use crate::editor::Editor;
use crate::indent::{Settings, Style};
use crate::selection::{Selection, SelectionSet};

fn two() -> Settings {
    Settings::new(2, Style::Spaces, 8).unwrap()
}

#[test]
fn tab_and_indent_region_reindent_xml() {
    let (mut editor, id) = editor_with(Mode::Xml, two(), "<a>\n|<b/>\n</a>\n");
    command(&mut editor, Editor::indent_for_tab).unwrap();
    assert_eq!(marked(&editor, id), "<a>\n  |<b/>\n</a>\n");
    let flat = "<a>\n<b c=\"1\"\nd=\"2\">\ntext\n</b>\n</a>\n";
    let (mut editor, id) = editor_with(Mode::Xml, two(), &format!("|{flat}"));
    let all = Selection {
        cursor: flat.len(),
        mark: Some(0),
        goal: None,
    };
    editor.windows[0].selections = SelectionSet::from_parts(vec![all], 0).unwrap();
    command(&mut editor, |editor| editor.indent_region(None, LIMIT)).unwrap();
    assert_eq!(
        editor.buffer(id).unwrap().text().to_string(),
        "<a>\n  <b c=\"1\"\n     d=\"2\">\ntext\n  </b>\n</a>\n"
    );
}

#[test]
fn ret_opens_a_line_between_a_start_tag_and_its_end_tag() {
    for (before, after) in [
        ("<a>\n  <x:b>|</x:b>", "<a>\n  <x:b>\n    |\n  </x:b>"),
        ("<a b=\"1\">|</a>", "<a b=\"1\">\n  |\n</a>"),
        // XML tells upper case from lower, and an element with nothing in it has no end tag.
        ("<LI>|</li>", "<LI>\n|</li>"),
        ("<a>\n  <br/>|</a>", "<a>\n  <br/>\n|</a>"),
        // `<br>` is an element as any other.
        ("<br>|</br>", "<br>\n  |\n</br>"),
    ] {
        let (mut editor, id) = editor_with(Mode::Xml, two(), before);
        ret(&mut editor);
        assert_eq!(marked(&editor, id), after, "{before:?}");
    }
}

#[test]
fn a_typed_end_tag_goes_back_to_its_element() {
    for (before, after) in [
        ("<a>\n  <b/>\n  </|", "<a>\n  <b/>\n</|"),
        ("<a>\n  <b>\n    </|", "<a>\n  <b>\n  </|"),
        ("<a>\n    x </|", "<a>\n    x </|"),
    ] {
        let (mut editor, id) = editor_with(Mode::Xml, two(), before);
        command(&mut editor, Editor::indent_typed_closers).unwrap();
        assert_eq!(marked(&editor, id), after, "{before:?}");
    }
}
