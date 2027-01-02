//! An indentation set by hand (ADR 0392): over every other source, until it is taken back.
//!
//! Must not depend on: `command` or `keymap`, threads or the file system.

use std::path::{Path, PathBuf};

use super::{IndentByHand, IndentNotSet};
use crate::buffer::{Buffer, BufferId, Mode, Replacement};
use crate::display_map::TabWidth;
use crate::editor::{Editor, IndentOnSave};
use crate::editorconfig::{Applied, Budget, File};
use crate::indent::{Origin, Style};
use crate::load::decode_all;

/// Levels of two columns, where Rust's are four.
const NARROW: &str = "fn f() {\n  if a {\n    b();\n  }\n}\n";

fn visiting(path: &str, text: &str) -> (Editor, BufferId) {
    let mut buffer = Buffer::visiting(PathBuf::from(path));
    buffer.apply_load(decode_all(text.as_bytes(), TabWidth::default()));
    buffer.judge_secret(Some(&[PathBuf::from(path)]));
    let mut editor = Editor::with_buffer(buffer);
    let id = editor.window().buffer();
    editor.read_indent(id);
    editor.settle_indent(id);
    (editor, id)
}

/// The size and style `id` has, and where its size came from.
fn indent(editor: &Editor, id: BufferId) -> (usize, Style, Origin) {
    let buffer = editor.buffer(id).unwrap();
    let settings = buffer.indent_settings();
    (
        settings.indent_size(),
        settings.style(),
        buffer.indent_origins().indent_size,
    )
}

const READ: (usize, Style, Origin) = (2, Style::Spaces, Origin::Text);
const THREE: (usize, Style, Origin) = (3, Style::Spaces, Origin::Hand);

#[test]
fn it_goes_over_every_other_source_until_it_is_taken_back() {
    let (mut editor, id) = visiting("/p/a.rs", NARROW);
    assert_eq!(indent(&editor, id), READ);
    editor
        .set_indent_by_hand(id, IndentByHand::Spaces(3))
        .unwrap();
    assert_eq!(indent(&editor, id), THREE);
    // Also over EditorConfig, a reading and a mode set after it.
    let file = File::parse("[*]\nindent_size = 5\n", &mut Budget::default());
    let applied = Applied::from_walk(
        Path::new("/p/a.rs"),
        vec![(PathBuf::from("/p/.editorconfig"), file)],
    );
    editor.set_editorconfig(id, Some(applied));
    assert_eq!(indent(&editor, id), THREE);
    editor.set_editorconfig(id, None);
    let (without, origins) = editor.indent_not_by_hand(id).unwrap();
    assert_eq!(
        (without.indent_size(), origins.indent_size),
        (2, Origin::Text)
    );
    assert!(editor.set_buffer_mode(id, Mode::C));
    assert_eq!(indent(&editor, id), THREE);
    assert!(editor.set_buffer_mode(id, Mode::Rust));
    editor.settle_indent(id);
    // Taken back, the text says again, at once.
    editor.set_indent_by_hand(id, IndentByHand::Unset).unwrap();
    assert_eq!(indent(&editor, id), READ);
}

#[test]
fn with_a_save_it_turns_a_file_to_another_width() {
    let (mut editor, id) = visiting("/p/a.rs", NARROW);
    editor.set_indent_on_save(IndentOnSave::All);
    editor
        .set_indent_by_hand(id, IndentByHand::Spaces(4))
        .unwrap();
    let text = |editor: &Editor| editor.buffer(id).unwrap().text().to_string();
    assert_eq!(text(&editor), NARROW, "it moves no line itself");
    let edit = Replacement {
        range: 0..0,
        text: "// x\n",
    };
    editor.apply_edits(id, &[edit]).unwrap();
    editor.start_save().unwrap();
    assert_eq!(
        text(&editor),
        "// x\nfn f() {\n    if a {\n        b();\n    }\n}\n"
    );
}

#[test]
fn tabs_are_one_a_level_and_never_in_yaml() {
    let (mut editor, id) = visiting("/p/a.rs", NARROW);
    editor.set_indent_by_hand(id, IndentByHand::Tabs).unwrap();
    assert_eq!(indent(&editor, id), (8, Style::Tabs, Origin::Hand));
    // A mode set after it that cannot have them keeps to spaces.
    assert!(editor.set_buffer_mode(id, Mode::Yaml));
    let in_yaml = indent(&editor, id);
    assert_eq!((in_yaml.1, in_yaml.2), (Style::Spaces, Origin::Default));
    let (mut editor, id) = visiting("/p/a.yaml", "a:\n  b: 1\n");
    let before = indent(&editor, id);
    assert_eq!(
        editor.set_indent_by_hand(id, IndentByHand::Tabs),
        Err(IndentNotSet::NoTabs)
    );
    assert_eq!(indent(&editor, id), before);
    editor
        .set_indent_by_hand(id, IndentByHand::Spaces(4))
        .unwrap();
    assert_eq!(indent(&editor, id), (4, Style::Spaces, Origin::Hand));
}

#[test]
fn what_cannot_be_set_changes_nothing() {
    let (mut editor, id) = visiting("/p/a.rs", NARROW);
    for size in [0, 33, u32::MAX] {
        assert_eq!(
            editor.set_indent_by_hand(id, IndentByHand::Spaces(size)),
            Err(IndentNotSet::Size)
        );
    }
    assert_eq!(indent(&editor, id), READ);
    let (mut editor, id) = visiting("/p/dune", "(a\n (b))\n");
    assert_eq!(
        editor.set_indent_by_hand(id, IndentByHand::Spaces(2)),
        Err(IndentNotSet::OneWidth)
    );
    assert_eq!(editor.set_indent_by_hand(id, IndentByHand::Unset), Ok(()));
}
