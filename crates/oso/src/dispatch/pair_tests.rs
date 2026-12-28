//! Scenario tests of typing in pairs with its keys, through the [`Dispatcher`] (ADR 0037, ADR
//! 0218): a typed bracket or quote, the closer typed over, `DEL` between a pair, a region
//! wrapped, a count, an input method's commit, a prompt, `electric-pair-mode`, and what each
//! undoes as.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU; these run on every OS with no
//! window.

use std::time::{Duration, Instant};

use oso_core::buffer::{Buffer, Mode};
use oso_core::command::{Args, Invocation};
use oso_core::editor::Editor;
use oso_core::key::KeySequence;
use oso_core::selection::{Selection, SelectionSet};
use oso_core::window::{Scroll, ViewSize};

use super::Dispatcher;

/// A dispatcher and an editor showing `marked` in `mode`, with a cursor at each `|`, which is
/// taken out.
fn at(mode: Mode, marked: &str) -> (Dispatcher, Editor) {
    let text = marked.replace('|', "");
    let mut buffer = Buffer::from_bytes("test", text.as_bytes());
    assert!(buffer.set_mode(mode));
    let mut editor = Editor::with_buffer(buffer);
    editor.set_view_size(ViewSize::new(10, 40));
    let mut cursors = Vec::new();
    for (index, _) in marked.match_indices('|') {
        cursors.push(Selection::at(index - cursors.len()));
    }
    let set = SelectionSet::from_parts(cursors, 0).unwrap();
    editor.restore_positions(set, Scroll::default());
    (Dispatcher::new(), editor)
}

fn send(dispatcher: &mut Dispatcher, editor: &mut Editor, keys: &str) {
    let keys: KeySequence = keys.parse().unwrap();
    dispatcher.handle_keys(editor, keys.0);
}

/// Runs the command `name`, with `count` as a prefix argument if any.
fn run(dispatcher: &mut Dispatcher, editor: &mut Editor, name: &str, count: Option<isize>) {
    let id = dispatcher.registry.lookup(name).unwrap();
    let args = count.map_or(Args::with_prefix(None), Args::numeric);
    let step = super::Step::MayJoin;
    let (_, result) = dispatcher.execute(editor, id, args, Invocation::default(), step);
    result.unwrap();
}

/// The text with `|` at each cursor.
fn marked(editor: &Editor) -> String {
    let mut text = editor.current().1.text().to_string();
    let selections: Vec<_> = editor
        .window()
        .selections
        .iter()
        .map(|s| s.cursor)
        .collect();
    for at in selections.into_iter().rev() {
        text.insert(at, '|');
    }
    text
}

#[test]
fn typed_brackets_and_quotes_pair_and_undo_with_the_typing() {
    let (mut dispatcher, mut editor) = at(Mode::Rust, "let x = |");
    for key in ["f", "(", "\"", "a", "\"", ")", ";"] {
        send(&mut dispatcher, &mut editor, key);
    }
    assert_eq!(marked(&editor), "let x = f(\"a\");|");
    send(&mut dispatcher, &mut editor, "C-z");
    assert_eq!(
        marked(&editor),
        "let x = |",
        "the typing undoes as one step"
    );
}

#[test]
fn del_between_an_empty_pair_deletes_both_unless_the_mode_is_off() {
    let (mut dispatcher, mut editor) = at(Mode::Rust, "f(|)");
    send(&mut dispatcher, &mut editor, "DEL");
    assert_eq!(marked(&editor), "f|");
    // Several cursors: each its own.
    let (mut dispatcher, mut editor) = at(Mode::Rust, "[|]\na|\n");
    send(&mut dispatcher, &mut editor, "DEL");
    assert_eq!(marked(&editor), "|\n|\n");
    // A count deletes characters only.
    let (mut dispatcher, mut editor) = at(Mode::Rust, "ab(|)");
    send(&mut dispatcher, &mut editor, "C-u 2 DEL");
    assert_eq!(marked(&editor), "a|)");
    // Nor does `C-d` back over one.
    let (mut dispatcher, mut editor) = at(Mode::Rust, "f(|)");
    send(&mut dispatcher, &mut editor, "C-u - 1 C-d");
    assert_eq!(marked(&editor), "f|)");
    let (mut dispatcher, mut editor) = at(Mode::Rust, "f(|)");
    run(&mut dispatcher, &mut editor, "electric-pair-mode", Some(0));
    send(&mut dispatcher, &mut editor, "DEL");
    assert_eq!(marked(&editor), "f|)");
}

#[test]
fn an_opener_wraps_the_region() {
    let (mut dispatcher, mut editor) = at(Mode::Markdown, "see |code now");
    send(&mut dispatcher, &mut editor, "C-SPC");
    send(&mut dispatcher, &mut editor, "M-f");
    send(&mut dispatcher, &mut editor, "`");
    assert_eq!(marked(&editor), "see `code`| now");
    send(&mut dispatcher, &mut editor, "C-z");
    assert_eq!(editor.current().1.text().to_string(), "see code now");
}

#[test]
fn a_count_an_input_methods_text_and_a_prompt_type_as_ever() {
    let (mut dispatcher, mut editor) = at(Mode::Rust, "|");
    send(&mut dispatcher, &mut editor, "C-u 3 (");
    assert_eq!(marked(&editor), "(((|");
    // Text of several characters, and a commit of a full-width bracket, are no pair.
    let (mut dispatcher, mut editor) = at(Mode::Markdown, "|");
    dispatcher.insert_text(&mut editor, "()");
    assert_eq!(marked(&editor), "()|");
    dispatcher.begin_composition(&mut editor);
    dispatcher.commit_text(&mut editor, "（");
    assert_eq!(marked(&editor), "()（|");
    // A prompt's answer is typed as it is.
    let (mut dispatcher, mut editor) = at(Mode::Rust, "|");
    send(&mut dispatcher, &mut editor, "M-x");
    assert!(editor.prompt().is_some());
    send(&mut dispatcher, &mut editor, "(");
    assert_eq!(editor.current().1.text().to_string(), "(");
}

#[test]
fn electric_pair_mode_turns_pairing_off_and_on() {
    let (mut dispatcher, mut editor) = at(Mode::Rust, "|");
    run(&mut dispatcher, &mut editor, "electric-pair-mode", None);
    assert!(!editor.electric_pair());
    send(&mut dispatcher, &mut editor, "(");
    assert_eq!(marked(&editor), "(|");
    run(&mut dispatcher, &mut editor, "electric-pair-mode", Some(1));
    assert!(editor.electric_pair());
    send(&mut dispatcher, &mut editor, "[");
    assert_eq!(marked(&editor), "([|]");
}

#[test]
fn spc_in_a_blade_echo_goes_on_both_sides_and_del_takes_both_back() {
    let (mut dispatcher, mut editor) = at(Mode::Blade, "<p>|</p>\n");
    send(&mut dispatcher, &mut editor, "{ { SPC");
    assert_eq!(marked(&editor), "<p>{{ | }}</p>\n");
    // Neither the cleaning of line ends nor the indentation touches them.
    run(
        &mut dispatcher,
        &mut editor,
        "delete-trailing-whitespace",
        None,
    );
    send(&mut dispatcher, &mut editor, "C-M-\\");
    assert_eq!(marked(&editor), "<p>{{ | }}</p>\n");
    send(&mut dispatcher, &mut editor, "DEL");
    assert_eq!(marked(&editor), "<p>{{|}}</p>\n");
    // A count is plain, and so is the mode when off.
    send(&mut dispatcher, &mut editor, "C-u 3 SPC");
    assert_eq!(marked(&editor), "<p>{{   |}}</p>\n");
    let (mut dispatcher, mut editor) = at(Mode::Blade, "{{|}}");
    run(&mut dispatcher, &mut editor, "electric-pair-mode", Some(0));
    send(&mut dispatcher, &mut editor, "SPC");
    assert_eq!(marked(&editor), "{{ |}}");
    // Over a region it takes the region's place.
    let (mut dispatcher, mut editor) = at(Mode::Blade, "{{|$x}}");
    send(&mut dispatcher, &mut editor, "C-SPC C-f C-f SPC");
    assert_eq!(marked(&editor), "{{ |}}");
    // An input method's full-width space too.
    let (mut dispatcher, mut editor) = at(Mode::Blade, "{{|}}");
    dispatcher.begin_composition(&mut editor);
    dispatcher.commit_text(&mut editor, "\u{3000}");
    assert_eq!(marked(&editor), "{{\u{3000}|}}");
}

#[test]
fn a_macro_of_an_echo_types_it_again() {
    let (mut dispatcher, mut editor) = at(Mode::Blade, "|");
    send(
        &mut dispatcher,
        &mut editor,
        "C-x ( { ! ! SPC $ x SPC ! ! } C-x )",
    );
    assert_eq!(marked(&editor), "{!! $x !!}|");
    send(&mut dispatcher, &mut editor, "C-x e");
    let until = Instant::now() + Duration::from_secs(10);
    while editor.macro_replaying() && Instant::now() < until {
        dispatcher.replay(&mut editor, until);
    }
    assert_eq!(marked(&editor), "{!! $x !!}{!! $x !!}|");
}
