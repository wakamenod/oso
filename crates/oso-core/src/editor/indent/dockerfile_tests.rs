//! Tests of the keys in a Dockerfile (ADR 0349): `RET`, `TAB`, `indent-region` and a save's
//! reindent by its rules.
//!
//! Must not depend on: `command` or `keymap`; the dispatcher's calls are written out here.

use super::languages_tests::{editor_with, ret};
use super::tests::{LIMIT, command, marked};
use crate::buffer::Mode;
use crate::editor::Editor;
use crate::indent::{Settings, Style};
use crate::selection::{Selection, SelectionSet};

/// `before` after `key`.
fn after(before: &str, settings: Settings, key: fn(&mut Editor)) -> String {
    let (mut editor, id) = editor_with(Mode::Dockerfile, settings, before);
    key(&mut editor);
    marked(&editor, id)
}

fn tab(editor: &mut Editor) {
    command(editor, Editor::indent_for_tab).unwrap();
}

#[test]
fn ret_goes_in_after_a_backslash_and_out_after_the_last_line() {
    for (before, expected) in [
        ("FROM a|\n", "FROM a\n|\n"),
        ("RUN a \\|\n", "RUN a \\\n    |\n"),
        ("RUN a \\\n  b \\|", "RUN a \\\n  b \\\n  |"),
        ("RUN a \\\n    b|\n", "RUN a \\\n    b\n|\n"),
        ("RUN a \\ |&& b", "RUN a \\\n    |&& b"),
        ("RUN <<EOF\n  a|\nEOF", "RUN <<EOF\n  a\n  |\nEOF"),
        (
            "RUN a \\|\nb\nRUN c \\|",
            "RUN a \\\n    |\nb\nRUN c \\\n    |",
        ),
    ] {
        assert_eq!(after(before, Settings::default(), ret), expected);
    }
    let tabs = Settings::new(8, Style::Tabs, 8).unwrap();
    assert_eq!(after("RUN a \\|", tabs, ret), "RUN a \\\n\t|");
}

#[test]
fn tab_moves_an_instruction_to_the_margin_and_a_line_after_it_from_there() {
    for (before, expected) in [
        ("  FROM |a", "FROM |a"),
        ("RUN a \\\n|b", "RUN a \\\n    |b"),
        ("RUN a \\\n|", "RUN a \\\n    |"),
        ("RUN a \\\n  b|", "RUN a \\\n  b|"),
        ("RUN <<EOF\na|\nEOF", "RUN <<EOF\na|\nEOF"),
    ] {
        assert_eq!(after(before, Settings::default(), tab), expected);
    }
}

#[test]
fn indent_region_follows_the_same_rules() {
    let text = "  FROM a\nRUN b \\\n&& c \\\n      d\nRUN <<EOF\n  e\nf\nEOF\n    CMD g\n";
    let (mut editor, id) = editor_with(Mode::Dockerfile, Settings::default(), &format!("|{text}"));
    let all = Selection {
        cursor: text.len(),
        mark: Some(0),
        goal: None,
    };
    editor.windows[0].selections = SelectionSet::from_parts(vec![all], 0).unwrap();
    command(&mut editor, |editor| editor.indent_region(None, LIMIT)).unwrap();
    assert_eq!(
        editor.buffer(id).unwrap().text().to_string(),
        "FROM a\nRUN b \\\n    && c \\\n      d\nRUN <<EOF\n  e\nf\nEOF\nCMD g\n"
    );
}
