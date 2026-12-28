//! A buffer's indentation: EditorConfig over the configuration over the default, kept through
//! a configuration's change and a mode's, with the tab width it is shown with.
//!
//! Must not depend on: `command` or `keymap`; the host's calls are written out here.

use std::path::PathBuf;

use crate::buffer::{Baseline, Buffer, BufferId, Mode};
use crate::display_map::TabWidth;
use crate::editor::Editor;
use crate::editorconfig::{Applied, Budget, File};
use crate::indent::{Origin, Origins, Settings, Style};
use crate::load::decode_all;

/// What `text`, an `.editorconfig` beside the file, gives a file `a.rs`.
fn applied(text: &str) -> Applied {
    let file = File::parse(text, &mut Budget::default());
    let files = vec![(PathBuf::from("/p/.editorconfig"), file)];
    Applied::from_walk(std::path::Path::new("/p/a.rs"), files)
}

/// An editor visiting `/p/a.rs`, shown with tabs `tab_width` wide.
fn visiting(tab_width: u32) -> (Editor, BufferId) {
    let mut buffer = Buffer::visiting(PathBuf::from("/p/a.rs"));
    buffer.apply_load(decode_all(b"fn a() {}\n", TabWidth::new(tab_width)));
    buffer.set_baseline(Baseline {
        location: PathBuf::from("/p/a.rs"),
        file: None,
    });
    let editor = Editor::with_buffer(buffer);
    let id = editor.window().buffer();
    (editor, id)
}

/// Each mode two spaces wide from the configuration, with tabs `tab_width` wide from it too.
fn configure(editor: &mut Editor, tab_width: u32) {
    let two = Settings::new(2, Style::Spaces, tab_width).unwrap();
    let origins = Origins {
        indent_size: Origin::Configuration,
        style: Origin::Configuration,
        tab_width: Origin::Configuration,
    };
    let modes = crate::editor::indent::compiled_modes();
    editor.set_mode_indents(modes.map(|mode| (mode, two, origins)));
}

fn of(editor: &Editor, id: BufferId) -> (Settings, Origins) {
    let buffer = editor.buffer(id).unwrap();
    (buffer.indent_settings(), buffer.indent_origins())
}

#[test]
fn editorconfig_wins_over_the_configuration_property_by_property() {
    let (mut editor, id) = visiting(4);
    configure(&mut editor, 4);
    editor.set_editorconfig(
        id,
        Some(applied("[*.rs]\nindent_style = tab\ntab_width = 4\n")),
    );
    let (settings, origins) = of(&editor, id);
    assert_eq!(settings, Settings::new(4, Style::Tabs, 4).unwrap());
    assert_eq!(
        origins,
        Origins {
            indent_size: Origin::EditorConfig,
            style: Origin::EditorConfig,
            tab_width: Origin::EditorConfig,
        },
        "indent_style = tab makes a level a tab"
    );
}

#[test]
fn a_configurations_change_keeps_what_editorconfig_gives() {
    let (mut editor, id) = visiting(8);
    editor.set_editorconfig(id, Some(applied("[*]\nindent_style = tab\n")));
    configure(&mut editor, 8);
    let (settings, origins) = of(&editor, id);
    assert_eq!(settings.style(), Style::Tabs);
    assert_eq!(settings.indent_size(), 8, "a tab of the width shown");
    assert_eq!(origins.style, Origin::EditorConfig);
    assert_eq!(origins.tab_width, Origin::Configuration);
}

#[test]
fn a_tab_width_other_than_the_one_shown_waits_for_the_next_visit() {
    let (mut editor, id) = visiting(8);
    editor.set_editorconfig(id, Some(applied("[*]\nindent_size = tab\ntab_width = 3\n")));
    let (settings, origins) = of(&editor, id);
    assert_eq!(settings, Settings::new(8, Style::Spaces, 8).unwrap());
    assert_eq!(origins.tab_width, Origin::Visited);
    assert_eq!(origins.indent_size, Origin::EditorConfig);
    configure(&mut editor, 4);
    assert_eq!(of(&editor, id).1.tab_width, Origin::Visited);
}

#[test]
fn with_no_editorconfig_a_buffer_takes_the_configuration() {
    let (mut editor, id) = visiting(4);
    configure(&mut editor, 4);
    editor.set_editorconfig(id, Some(applied("[*.md]\nindent_size = 3\n")));
    let (settings, origins) = of(&editor, id);
    assert_eq!(settings, Settings::new(2, Style::Spaces, 4).unwrap());
    assert_eq!(origins.indent_size, Origin::Configuration);
    editor.set_editorconfig(id, None);
    assert_eq!(editor.buffer(id).unwrap().editorconfig(), None);
    assert_eq!(
        of(&editor, id).0,
        Settings::new(2, Style::Spaces, 4).unwrap()
    );
}

#[test]
fn the_defaults_say_so() {
    let (editor, id) = visiting(8);
    assert_eq!(of(&editor, id), (Settings::default(), Origins::default()));
    assert_eq!(Origins::default().tab_width, Origin::Default);
}

#[test]
fn an_internal_buffer_takes_nothing() {
    let mut editor = Editor::with_buffer(Buffer::from_text("a", ""));
    let id = editor.add_buffer(Buffer::internal("*x*"));
    editor.set_editorconfig(id, Some(applied("[*]\nindent_size = 3\n")));
    assert_eq!(
        editor.buffer(id).unwrap().indent_settings(),
        Settings::default()
    );
}

#[test]
fn a_new_name_asks_for_its_editorconfig_once() {
    let (mut editor, id) = visiting(8);
    editor.request_editorconfig(id);
    editor.request_editorconfig(id);
    let requests = editor.take_editorconfig_requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].buffer, id);
    assert_eq!(requests[0].location, PathBuf::from("/p/a.rs"));
    assert!(editor.take_editorconfig_requests().is_empty());
}

#[test]
fn a_buffer_with_no_file_is_shown_with_the_default_tab_width() {
    let mut editor = Editor::with_buffer(Buffer::from_text("*scratch*", ""));
    let id = editor.window().buffer();
    configure(&mut editor, 4);
    let (settings, origins) = of(&editor, id);
    assert_eq!(settings.tab_width(), TabWidth::new(8));
    assert_eq!(origins.tab_width, Origin::Default);
}

#[test]
fn a_mode_set_keeps_what_editorconfig_gives() {
    let (mut editor, id) = visiting(8);
    configure(&mut editor, 8);
    editor.set_editorconfig(id, Some(applied("[*]\nindent_style = tab\n")));
    assert!(editor.set_buffer_mode(id, Mode::Toml));
    assert_eq!(editor.buffer(id).unwrap().mode(), Mode::Toml);
    assert_eq!(of(&editor, id).0.style(), Style::Tabs);
    let internal = editor.add_buffer(Buffer::internal("*x*"));
    assert!(!editor.set_buffer_mode(internal, Mode::Rust));
}

#[test]
fn what_is_read_applies_only_while_the_file_is_where_it_was_asked_about() {
    let (mut editor, id) = visiting(8);
    editor.request_editorconfig(id);
    let request = editor.take_editorconfig_requests().pop().unwrap();
    let mut moved = request.clone();
    moved.location = PathBuf::from("/q/a.rs");
    assert!(!editor.editorconfig_read(&moved, Some(applied("[*]\nindent_size = 3\n"))));
    assert_eq!(editor.buffer(id).unwrap().editorconfig(), None);
    assert!(editor.editorconfig_read(&request, Some(applied("[*]\nindent_size = 3\n"))));
    assert_eq!(of(&editor, id).0.indent_size(), 3);
}

/// ADR 0364: a `.m` file whose text says another language leaves Objective-C mode once it is all in,
/// but not a mode set by hand; and a `.h` file of Objective-C's enters it so.
#[test]
fn a_loaded_file_of_objective_c_s_names_goes_by_its_text() {
    let load_as = |name: &str, text: &str, by_hand: Option<Mode>| {
        let path = PathBuf::from("/p").join(name);
        let mut buffer = Buffer::visiting(path.clone());
        buffer.judge_secret(Some(&[path]));
        buffer.apply_load(decode_all(text.as_bytes(), TabWidth::default()));
        let mut editor = Editor::with_buffer(buffer);
        let id = editor.window().buffer();
        if let Some(mode) = by_hand {
            editor.set_buffer_mode(id, mode);
        }
        editor.loaded(id);
        editor.buffer(id).unwrap().mode()
    };
    let load = |text: &str, by_hand| load_as("add.m", text, by_hand);
    let matlab = "% Adds.\nfunction y = add(a)\n";
    assert_eq!(load(matlab, None), Mode::Fundamental);
    assert_eq!(load(matlab, Some(Mode::Python)), Mode::Python);
    assert_eq!(load("#import \"A.h\"\n", None), Mode::ObjectiveC);
    let header = "@class Tide;\n";
    assert_eq!(load_as("a.h", header, None), Mode::ObjectiveC);
    assert_eq!(load_as("a.h", header, Some(Mode::C)), Mode::C);
    assert_eq!(load_as("a.h", "class Tide;\n", None), Mode::Cpp);
}

/// ADR 0192, step 6: a file whose name gives no mode takes its shebang's once its text is all
/// in and judged ordinary, with that mode's indentation; one still loading, unjudged or secret,
/// or whose mode was set meanwhile, keeps its own, and an edit of the line since changes
/// nothing.
#[test]
fn a_loaded_script_takes_its_shebangs_mode_unless_it_may_hold_secrets() {
    let script = "#!/usr/bin/env ruby\nputs 1\n";
    let load = |path: &str, text: &str, judged: bool, done: bool| {
        let path = PathBuf::from(path);
        let mut buffer = Buffer::visiting(path.clone());
        if judged {
            buffer.judge_secret(Some(&[path]));
        }
        let mut snapshot = decode_all(text.as_bytes(), TabWidth::default());
        snapshot.done = done;
        buffer.apply_load(snapshot);
        let editor = Editor::with_buffer(buffer);
        let id = editor.window().buffer();
        (editor, id)
    };
    let loaded = |path: &str, text: &str, judged: bool, done: bool| {
        let (mut editor, id) = load(path, text, judged, done);
        editor.loaded(id);
        let buffer = editor.buffer(id).unwrap();
        (buffer.mode(), buffer.indent_settings().indent_size())
    };
    assert_eq!(loaded("/p/bin/setup", script, true, true), (Mode::Ruby, 2));
    assert_eq!(loaded("/p/bin/up", "#!/bin/sh\n", true, true).0, Mode::Bash);
    assert_eq!(
        loaded("/p/bin/setup", script, true, false).0,
        Mode::Fundamental,
        "loading"
    );
    assert_eq!(
        loaded("/p/bin/setup", script, false, true).0,
        Mode::Fundamental,
        "unjudged"
    );
    assert_eq!(
        loaded("/p/.ssh/rc", "#!/bin/sh\n", true, true).0,
        Mode::Fundamental
    );
    assert_eq!(loaded("/p/notes.md", script, true, true).0, Mode::Markdown);

    let (mut editor, id) = load("/p/bin/setup", script, true, true);
    assert!(editor.set_buffer_mode(id, Mode::Toml));
    editor.loaded(id);
    assert_eq!(
        editor.buffer(id).unwrap().mode(),
        Mode::Toml,
        "set meanwhile"
    );

    // The line edited after the load: the file still gives what it gave then.
    let (mut editor, id) = load("/p/bin/notes", "plain\n", true, true);
    editor.loaded(id);
    crate::editor::edit_tests::plain_edit(&mut editor, id, 0..0, "#!/bin/sh\n");
    let buffer = editor.buffer(id).unwrap();
    assert_eq!(buffer.file_mode(), Mode::Fundamental);
    assert_eq!(buffer.interpreter(), None);
}
