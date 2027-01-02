//! Reading a buffer's indentation from its text (ADR 0392): what is read and what is not, what
//! comes before the answer, and that a late answer lands nowhere else.
//!
//! Must not depend on: `command` or `keymap`, threads or the file system: a test runs the readings
//! itself, when the host's thread would.

use std::path::{Path, PathBuf};

use super::IndentRead;
use crate::buffer::{Baseline, Buffer, BufferId, Mode};
use crate::display_map::TabWidth;
use crate::editor::{Editor, IndentOnSave, ProjectRequest};
use crate::editorconfig::{Applied, Budget, File};
use crate::indent::{Origin, Settings, Style};
use crate::load::decode_all;
use crate::selection::{Selection, SelectionSet};

/// A Rust file with levels of two columns, where the mode's are four.
const NARROW: &str = "fn f() {\n  if a {\n    b();\n  }\n}\n";

/// The same with levels of a tab.
const TABS: &str = "fn f() {\n\tif a {\n\t\tb();\n\t}\n}\n";

/// An editor visiting `text` as the file `path`, judged and whole, as the host leaves it before it
/// asks for the reading.
fn visiting(path: &str, text: &str) -> (Editor, BufferId) {
    let mut buffer = Buffer::visiting(PathBuf::from(path));
    buffer.apply_load(decode_all(text.as_bytes(), TabWidth::default()));
    buffer.judge_secret(Some(&[PathBuf::from(path)]));
    buffer.set_baseline(Baseline {
        location: PathBuf::from(path),
        file: None,
    });
    let editor = Editor::with_buffer(buffer);
    let id = editor.window().buffer();
    (editor, id)
}

/// Runs the readings asked for, as the host's thread does, without giving their answers.
fn run(editor: &mut Editor) -> Vec<IndentRead> {
    let jobs = editor.take_indent_jobs();
    jobs.iter().map(super::IndentJob::run).collect()
}

/// Asks for the reading of `id`, runs it and gives the answer. Returns whether there was one.
fn read(editor: &mut Editor, id: BufferId) -> bool {
    editor.read_indent(id);
    let answers = run(editor);
    for answer in &answers {
        editor.indent_read(*answer);
    }
    !answers.is_empty()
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

fn text(editor: &Editor, id: BufferId) -> String {
    editor.buffer(id).unwrap().text().to_string()
}

/// What an `.editorconfig` holding `config` gives the file.
fn applied(config: &str) -> Applied {
    let file = File::parse(config, &mut Budget::default());
    Applied::from_walk(
        Path::new("/p/a.rs"),
        vec![(PathBuf::from("/p/.editorconfig"), file)],
    )
}

const FOUR: (usize, Style, Origin) = (4, Style::Spaces, Origin::Default);
const TWO: (usize, Style, Origin) = (2, Style::Spaces, Origin::Text);

#[test]
fn a_file_takes_the_indentation_of_its_text() {
    let (mut editor, id) = visiting("/p/a.rs", NARROW);
    assert_eq!(indent(&editor, id), FOUR);
    assert!(read(&mut editor, id));
    assert_eq!(indent(&editor, id), TWO);
    let origins = editor.buffer(id).unwrap().indent_origins();
    assert_eq!(origins.style, Origin::Text);
    assert_eq!(origins.tab_width, Origin::Default, "never read");

    let (mut editor, id) = visiting("/p/a.rs", TABS);
    read(&mut editor, id);
    assert_eq!(indent(&editor, id), (8, Style::Tabs, Origin::Text));

    // A text that says nothing leaves the mode's.
    let (mut editor, id) = visiting("/p/a.rs", "fn f() {}\n");
    assert!(read(&mut editor, id));
    assert_eq!(indent(&editor, id), FOUR);
}

#[test]
fn it_goes_over_the_configuration_and_under_editorconfig() {
    let (mut editor, id) = visiting("/p/a.rs", NARROW);
    let mut indents = crate::editor::indent::settings::compiled_mode_indents();
    for (_, settings, origins) in &mut indents {
        *settings = Settings::new(3, Style::Spaces, 8).unwrap();
        origins.indent_size = Origin::Configuration;
    }
    read(&mut editor, id);
    editor.set_mode_indents(indents);
    assert_eq!(indent(&editor, id), TWO);

    for (config, wanted) in [
        (
            "[*]\nindent_size = 3\n",
            (3, Style::Spaces, Origin::EditorConfig),
        ),
        // Only a style: the text's size goes with its own.
        ("[*]\nindent_style = space\n", TWO),
        (
            "[*]\nindent_style = tab\n",
            (8, Style::Tabs, Origin::EditorConfig),
        ),
        ("[*]\ntab_width = 8\n", TWO),
    ] {
        editor.set_editorconfig(id, Some(applied(config)));
        assert_eq!(indent(&editor, id), wanted, "{config}");
    }
    // A file with tabs under an EditorConfig that wants spaces: the configuration's size.
    let (mut editor, id) = visiting("/p/a.rs", TABS);
    editor.set_editorconfig(id, Some(applied("[*]\nindent_style = space\n")));
    read(&mut editor, id);
    assert_eq!(indent(&editor, id), FOUR);
}

#[test]
fn a_command_before_the_answer_indents_by_the_text_all_the_same() {
    for (key, wanted) in [
        ("TAB", "fn f() {\n  if a {\n    b();\n    c();\n  }\n}\n"),
        ("RET", "fn f() {\n  if a {\n    b();\n\n    c();\n  }\n}\n"),
    ] {
        let typed = NARROW.replace("b();\n", "b();\nc();\n");
        let (mut editor, id) = visiting("/p/a.rs", &typed);
        editor.read_indent(id);
        let late = run(&mut editor);
        let at = typed.find("c();").unwrap();
        crate::editor::trim_tests::put_cursor(&mut editor, at);
        editor.begin_command();
        editor.begin_undo_group();
        if key == "TAB" {
            editor.indent_for_tab().unwrap();
        } else {
            editor.newline("\n", 1, true, 1 << 20).unwrap();
        }
        editor.end_undo_group();
        editor.end_command();
        assert_eq!(text(&editor, id), wanted, "{key}");
        assert_eq!(indent(&editor, id), TWO, "{key}");
        // The thread's answer comes after it, and changes nothing.
        for answer in late {
            editor.indent_read(answer);
        }
        assert_eq!(indent(&editor, id), TWO, "{key}");
    }
}

#[test]
fn a_region_of_a_file_out_of_place_throughout_goes_to_the_modes_width() {
    // One line stands at two columns by chance.
    let messy = "fn f() {\nlet x = 1;\n  if x {\ny();\n}\n}\n";
    let (mut editor, id) = visiting("/p/a.rs", messy);
    editor.read_indent(id);
    let mut whole = Selection::at(0);
    whole.mark = Some(messy.len());
    editor.current_mut().0.selections = SelectionSet::from_parts(vec![whole], 0).unwrap();
    editor.begin_command();
    editor.indent_region(None, 1 << 20).unwrap();
    editor.end_command();
    assert_eq!(
        text(&editor, id),
        "fn f() {\n    let x = 1;\n    if x {\n        y();\n    }\n}\n"
    );
    assert_eq!(indent(&editor, id), FOUR);
}

#[test]
fn a_save_before_the_answer_moves_no_line_by_the_wrong_width() {
    let (mut editor, id) = visiting("/p/a.rs", NARROW);
    editor.set_indent_on_save(IndentOnSave::All);
    editor.read_indent(id);
    let late = run(&mut editor);
    let edit = crate::buffer::Replacement {
        range: 0..0,
        text: "// x\n",
    };
    editor.apply_edits(id, &[edit]).unwrap();
    editor.start_save().unwrap();
    assert_eq!(text(&editor, id), format!("// x\n{NARROW}"));
    assert_eq!(editor.take_save_jobs().pop().unwrap().reindented, 0);
    for answer in late {
        editor.indent_read(answer);
    }
    assert_eq!(indent(&editor, id), TWO);
}

#[test]
fn an_answer_after_an_edit_is_of_the_file_as_it_was_read() {
    let (mut editor, id) = visiting("/p/a.rs", NARROW);
    editor.read_indent(id);
    let late = run(&mut editor);
    let edit = crate::buffer::Replacement {
        range: 0..usize::MAX,
        text: TABS,
    };
    editor.apply_edits(id, &[edit]).unwrap();
    editor.indent_read(late[0]);
    assert_eq!(indent(&editor, id), TWO);
}

#[test]
fn a_late_answer_lands_on_no_other_buffer_mode_or_reading() {
    // Killed: the buffer that stands for it then is not touched.
    let (mut editor, id) = visiting("/p/a.rs", NARROW);
    editor.read_indent(id);
    let late = run(&mut editor);
    editor.kill_buffer(id);
    editor.indent_read(late[0]);
    assert!(editor.buffer(id).is_none());
    let other = editor.window().buffer();
    assert_ne!(indent(&editor, other).2, Origin::Text);

    // Another mode by hand: the older answer is by the older rules.
    let (mut editor, id) = visiting("/p/a.rs", NARROW);
    editor.read_indent(id);
    let late = run(&mut editor);
    assert!(editor.set_buffer_mode(id, Mode::Json));
    editor.settle_indent(id);
    let now = indent(&editor, id);
    editor.indent_read(late[0]);
    assert_eq!(indent(&editor, id), now);
    // One whose lines no rules move is not read, and keeps nothing of the older rules'.
    assert!(read(&mut editor, id));
    assert!(editor.set_buffer_mode(id, Mode::Rust));
    editor.settle_indent(id);
    assert_eq!(indent(&editor, id), TWO);
    assert!(editor.set_buffer_mode(id, Mode::Fundamental));
    assert!(editor.take_indent_jobs().is_empty());
    assert_eq!(indent(&editor, id), FOUR);

    // Read again meanwhile: only the newest answer counts, whichever comes first.
    let (mut editor, id) = visiting("/p/a.rs", NARROW);
    editor.read_indent(id);
    let first = run(&mut editor);
    let whole = decode_all(TABS.as_bytes(), TabWidth::default());
    editor.buffer_mut(id).unwrap().apply_load(whole);
    editor.read_indent(id);
    let second = run(&mut editor);
    editor.indent_read(second[0]);
    editor.indent_read(first[0]);
    assert_eq!(indent(&editor, id), (8, Style::Tabs, Origin::Text));
}

#[test]
fn a_buffer_that_may_hold_secrets_is_not_read_nor_by_its_save() {
    let not_read = |mut editor: Editor, id: BufferId| {
        editor.set_indent_on_save(IndentOnSave::All);
        editor.read_indent(id);
        assert!(editor.take_indent_jobs().is_empty());
        editor.begin_command();
        editor.end_command();
        let edit = crate::buffer::Replacement {
            range: 0..0,
            text: "// x\n",
        };
        editor.apply_edits(id, &[edit]).unwrap();
        editor.start_save().unwrap();
        assert_eq!(indent(&editor, id), FOUR);
        assert!(
            text(&editor, id).contains("\n    if a {\n"),
            "by the mode's"
        );
    };
    let (editor, id) = visiting("/p/credentials.rs", NARROW);
    assert!(editor.buffer(id).unwrap().is_secret());
    not_read(editor, id);
    // Not judged yet.
    let mut buffer = Buffer::visiting(PathBuf::from("/p/a.rs"));
    buffer.apply_load(decode_all(NARROW.as_bytes(), TabWidth::default()));
    let editor = Editor::with_buffer(buffer);
    let id = editor.window().buffer();
    assert!(editor.buffer(id).unwrap().is_secret());
    not_read(editor, id);
    // Withheld from agents alone.
    let (mut editor, id) = visiting("/p/a.rs", NARROW);
    editor.buffer_mut(id).unwrap().withhold_from_agents();
    not_read(editor, id);
}

#[test]
fn what_was_read_stays_when_a_secret_comes_in_later() {
    let (mut editor, id) = visiting("/p/a.rs", NARROW);
    read(&mut editor, id);
    editor.buffer_mut(id).unwrap().treat_as_secret();
    assert!(!read(&mut editor, id));
    assert_eq!(indent(&editor, id), TWO);
}

#[test]
fn nothing_is_read_where_it_could_not_matter() {
    for (path, content) in [
        ("/p/a.go", "func f() {\n  a()\n}\n"),
        ("/p/a.dart", "f() {\n    a();\n}\n"),
        ("/p/dune", "(a\n   (b))\n"),
        ("/p/a.md", "- a\n    - b\n"),
        ("/p/a.txt", "a\n  b\n"),
        ("/p/Makefile", "a:\n\tb\n"),
    ] {
        let (mut editor, id) = visiting(path, content);
        editor.read_indent(id);
        assert!(editor.take_indent_jobs().is_empty(), "{path}");
    }
    // EditorConfig gives the size.
    let (mut editor, id) = visiting("/p/a.rs", NARROW);
    editor.set_editorconfig(id, Some(applied("[*]\nindent_size = 3\n")));
    assert!(!read(&mut editor, id));
    // Turned off.
    let (mut editor, id) = visiting("/p/a.rs", NARROW);
    editor.set_indent_from_text(false);
    assert!(!read(&mut editor, id));
    assert_eq!(indent(&editor, id), FOUR);
}

#[test]
fn turning_it_off_and_on_reaches_the_open_buffers() {
    let (mut editor, id) = visiting("/p/a.rs", NARROW);
    read(&mut editor, id);
    editor.set_indent_from_text(true);
    assert!(editor.take_indent_jobs().is_empty(), "it was on");
    // An answer under way when it is turned off lands nowhere.
    editor.read_indent(id);
    let late = run(&mut editor);
    editor.set_indent_from_text(false);
    assert_eq!(indent(&editor, id), FOUR);
    editor.indent_read(late[0]);
    assert_eq!(indent(&editor, id), FOUR);
    editor.set_indent_from_text(true);
    for answer in run(&mut editor) {
        editor.indent_read(answer);
    }
    assert_eq!(indent(&editor, id), TWO);
}

#[test]
fn a_file_written_where_no_editorconfig_gives_a_size_is_read_then() {
    let (mut editor, id) = visiting("/p/a.rs", NARROW);
    editor.set_editorconfig(id, Some(applied("[*]\nindent_size = 3\n")));
    assert!(!read(&mut editor, id));
    let content = editor.buffer(id).unwrap().content_id();
    let stamp = crate::editor::trim_tests::stamp();
    let to = PathBuf::from("/q/a.rs");
    editor.written_elsewhere(id, to.clone(), content, to.clone(), stamp, |buffer| {
        buffer.judge_secret(Some(&[PathBuf::from("/q/a.rs")]));
    });
    let request: ProjectRequest = editor.take_editorconfig_requests().pop().unwrap();
    assert!(editor.editorconfig_read(&request, None));
    for answer in run(&mut editor) {
        editor.indent_read(answer);
    }
    assert_eq!(indent(&editor, id), TWO);
}

/// A compose file whose levels are four deep.
const COMPOSE: &str = "services:\n    web:\n        image: a\n    db:\n        image: b\n";

#[test]
fn a_yaml_file_is_read_by_the_lines_under_its_keys_and_no_save_moves_it() {
    let (mut editor, id) = visiting("/p/docker-compose.yml", COMPOSE);
    assert_eq!(indent(&editor, id), (2, Style::Spaces, Origin::Default));
    assert!(read(&mut editor, id));
    assert_eq!(indent(&editor, id), (4, Style::Spaces, Origin::Text));
    // Lines out of place, and a width set by hand over it: still no line moves.
    editor.set_indent_on_save(IndentOnSave::All);
    let edit = crate::buffer::Replacement {
        range: 0..0,
        text: "x:\n   y: 1\n",
    };
    editor.apply_edits(id, &[edit]).unwrap();
    let before = text(&editor, id);
    editor
        .set_indent_by_hand(id, crate::editor::IndentByHand::Spaces(3))
        .unwrap();
    editor.start_save().unwrap();
    assert_eq!(text(&editor, id), before);
    assert_eq!(editor.take_save_jobs().pop().unwrap().reindented, 0);
    let mut whole = Selection::at(0);
    whole.mark = Some(before.len());
    editor.current_mut().0.selections = SelectionSet::from_parts(vec![whole], 0).unwrap();
    assert!(editor.indent_region(None, 1 << 20).is_err());
    assert_eq!(text(&editor, id), before);
    // One that may hold secrets is not read.
    let (mut editor, id) = visiting("/p/credentials.yml", COMPOSE);
    assert!(!read(&mut editor, id));
}
