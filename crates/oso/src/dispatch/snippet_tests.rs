//! Scenario tests of filling in what a completion put in with its keys, through the
//! [`Dispatcher`] (ADR 0379): `TAB`, `S-TAB` and `C-g`, what is typed over an argument, a bracket
//! or a quote there, the closer typed over, `DEL`, undo, the popup's keys first, and that the
//! agent has none of it; and a call put in as an argument of another.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU; these run on every OS with no
//! window.

use std::ops::Range;

use oso_core::buffer::{Buffer, ServerMark};
use oso_core::command::Reach;
use oso_core::editor::{CompletionPopupAnswer, CompletionPopupItem, Editor};
use oso_core::key::KeySequence;
use oso_core::selection::SelectionSet;
use oso_core::window::ViewSize;

use super::Dispatcher;
use super::args::Given;

fn send(dispatcher: &mut Dispatcher, editor: &mut Editor, keys: &str) {
    let keys: KeySequence = keys.parse().unwrap();
    dispatcher.handle_keys(editor, keys.0);
}

/// A stop with one place.
fn one(place: Range<usize>) -> Vec<Range<usize>> {
    std::iter::once(place).collect()
}

/// Opens the popup over a call of `name` with `arguments`.
fn offer(editor: &mut Editor, name: &str, arguments: &[&str]) {
    let mut text = format!("{name}(");
    let mut stops = Vec::new();
    for (at, argument) in arguments.iter().enumerate() {
        text.push_str(if at == 0 { "" } else { ", " });
        stops.push(one(text.len()..text.len() + argument.len()));
        text.push_str(argument);
    }
    text.push(')');
    stops.push(one(text.len()..text.len()));
    let at = editor.ask_at();
    let answer = CompletionPopupAnswer {
        serial: 1,
        incomplete: false,
        invoked: false,
        at,
        revision: at.revision,
        items: vec![CompletionPopupItem {
            label: name.into(),
            annotation: "".into(),
            filter: None,
            text: text.into(),
            stops: stops.into(),
            choices: Box::default(),
            kind: Default::default(),
            as_is: true,
            own: false,
            range: None,
            extra: Vec::new(),
        }],
    };
    editor.open_completion_popup(answer).unwrap();
}

/// Opens the popup over plain `names`.
fn offer_names(editor: &mut Editor, names: &[&str]) {
    let at = editor.ask_at();
    let items = (names.iter())
        .map(|&name| CompletionPopupItem {
            label: name.into(),
            annotation: "".into(),
            filter: None,
            text: name.into(),
            stops: Box::default(),
            choices: Box::default(),
            kind: Default::default(),
            as_is: true,
            own: false,
            range: None,
            extra: Vec::new(),
        })
        .collect();
    let answer = CompletionPopupAnswer {
        serial: 1,
        incomplete: false,
        invoked: false,
        at,
        revision: at.revision,
        items,
    };
    editor.open_completion_popup(answer).unwrap();
}

/// A dispatcher and an editor of C++ where `RET` put in `add(int a, char *b)` for `ad`, before a `;`.
fn called() -> (Dispatcher, Editor) {
    let mut editor = Editor::with_buffer(Buffer::from_text("t.cpp", "ad;\n"));
    editor.set_view_size(ViewSize::new(10, 60));
    let id = editor.window().buffer();
    let buffer = editor.buffer_mut(id).unwrap();
    buffer.set_followed(true);
    buffer.set_server(Some(ServerMark::Ready));
    editor.current_mut().0.selections = SelectionSet::new(2);
    let mut dispatcher = Dispatcher::new();
    offer(&mut editor, "add", &["int a", "char *b"]);
    send(&mut dispatcher, &mut editor, "RET");
    assert_eq!(text(&editor), "add(int a, char *b);\n");
    (dispatcher, editor)
}

fn text(editor: &Editor) -> String {
    editor.current().1.text().to_string()
}

fn cursor(editor: &Editor) -> usize {
    editor.window().selections.primary().cursor
}

fn after(keys: &str) -> (String, usize) {
    let (mut d, mut editor) = called();
    send(&mut d, &mut editor, keys);
    (text(&editor), cursor(&editor))
}

#[test]
fn typing_replaces_each_argument_and_tab_goes_on() {
    assert_eq!(after("1 TAB s TAB"), ("add(1, s);\n".into(), 9));
    // Past the last one, `TAB` is what it is in the buffer.
    let (mut d, mut editor) = called();
    send(&mut d, &mut editor, "1 TAB s TAB");
    assert!(!editor.snippet_filling());
    send(&mut d, &mut editor, "TAB");
    assert_ne!(text(&editor), "add(1, s);\n", "it indents");
    // Back to the first, which is selected again.
    assert_eq!(after("1 2 TAB S-TAB 3"), ("add(3, char *b);\n".into(), 5));
    // Skipped, a name stays as text.
    assert_eq!(after("TAB s TAB"), ("add(int a, s);\n".into(), 13));
}

#[test]
fn c_g_ends_it_and_leaves_the_text() {
    let (mut d, mut editor) = called();
    send(&mut d, &mut editor, "1 C-g");
    assert!(!editor.snippet_filling());
    assert_eq!(
        (text(&editor), cursor(&editor)),
        ("add(1, char *b);\n".into(), 5)
    );
}

#[test]
fn a_bracket_or_a_quote_replaces_an_argument_and_pairs() {
    assert_eq!(after("("), ("add((), char *b);\n".into(), 5));
    assert_eq!(after("TAB \""), ("add(int a, \"\");\n".into(), 12));
    assert_eq!(
        after("TAB \" x \" TAB"),
        ("add(int a, \"x\");\n".into(), 15)
    );
    // Over a region the person made, it wraps, as anywhere (ADR 0218).
    assert_eq!(after("x C-SPC C-b ("), ("add((x), char *b);\n".into(), 5));
}

#[test]
fn the_closer_is_stepped_over_and_that_ends_it() {
    let (mut d, mut editor) = called();
    send(&mut d, &mut editor, "1 TAB s )");
    assert_eq!((text(&editor), cursor(&editor)), ("add(1, s);\n".into(), 9));
    assert!(!editor.snippet_filling());
    // Over an argument not typed yet, it goes too.
    assert_eq!(after("1 TAB )"), ("add(1, );\n".into(), 8));
    // In the first one it is a character as any.
    assert_eq!(after(")"), ("add(), char *b);\n".into(), 5));
}

#[test]
fn with_pairs_off_only_the_snippet_s_closer_is_stepped_over() {
    let (mut d, mut editor) = called();
    send(&mut d, &mut editor, "C-g");
    editor.undo().unwrap();
    editor.set_electric_pair(false);
    offer(&mut editor, "add", &["int a"]);
    send(&mut d, &mut editor, "RET ( ) )");
    assert_eq!((text(&editor), cursor(&editor)), ("add(());\n".into(), 7));
    send(&mut d, &mut editor, ")");
    assert_eq!(text(&editor), "add(()));\n");
}

#[test]
fn deleting_clears_an_argument_and_motions_edit_it() {
    assert_eq!(after("DEL 2"), ("add(2, char *b);\n".into(), 5));
    assert_eq!(after("C-d 2"), ("add(2, char *b);\n".into(), 5));
    // A motion hides the region, so typing goes in the name.
    assert_eq!(after("C-b x"), ("add(int xa, char *b);\n".into(), 9));
    // Out of the call, `TAB` is the buffer's again.
    let (mut d, mut editor) = called();
    send(&mut d, &mut editor, "C-e");
    assert!(!editor.snippet_filling());
}

#[test]
fn undo_goes_back_through_the_arguments_to_the_word() {
    let (mut d, mut editor) = called();
    send(&mut d, &mut editor, "1 C-z");
    assert_eq!(text(&editor), "add(int a, char *b);\n");
    assert!(editor.snippet_filling());
    send(&mut d, &mut editor, "TAB s TAB");
    assert_eq!(text(&editor), "add(int a, s);\n");
    let (mut d, mut editor) = called();
    send(&mut d, &mut editor, "C-z");
    assert_eq!(text(&editor), "ad;\n");
    assert!(!editor.snippet_filling());
}

#[test]
fn the_popup_s_keys_come_first_while_it_is_open() {
    let (mut d, mut editor) = called();
    send(&mut d, &mut editor, "t w");
    offer(&mut editor, "twice", &["int x"]);
    send(&mut d, &mut editor, "C-g");
    assert!(editor.completion_popup().is_none() && editor.snippet_filling());
    offer(&mut editor, "twice", &["int x"]);
    // Moved in the list, here round to its one row, so that `TAB` puts it in.
    send(&mut d, &mut editor, "C-n TAB TAB TAB");
    assert_eq!(text(&editor), "add(twice(int x), char *b);\n");
    let range = editor.window().selections.primary().range();
    assert_eq!(&text(&editor)[range], "char *b", "past the call, and on");
}

/// TAB leaves what is typed and goes on (the author, 2026-12-31).
#[test]
fn tab_with_the_list_open_goes_on_and_ret_puts_the_row_in() {
    for (keys, after) in [
        ("TAB", "add(in, char *b);\n"),
        ("RET", "add(int, char *b);\n"),
        ("C-n TAB", "add(int8_t, char *b);\n"),
        ("C-n C-p TAB", "add(int, char *b);\n"),
    ] {
        let (mut d, mut editor) = called();
        send(&mut d, &mut editor, "i n");
        offer_names(&mut editor, &["int", "int8_t"]);
        send(&mut d, &mut editor, keys);
        assert_eq!(text(&editor), after, "{keys}");
        assert!(editor.snippet_filling(), "{keys}");
    }
}

/// TAB on a row typed whole goes on (the author, 2026-12-30); `RET` puts it in and stays.
#[test]
fn tab_on_an_item_typed_whole_goes_on_in_one_press_and_ret_stays() {
    for (key, after) in [("TAB", "char *b"), ("RET", "")] {
        let (mut d, mut editor) = called();
        send(&mut d, &mut editor, "i n t");
        offer_names(&mut editor, &["int", "int8_t"]);
        send(&mut d, &mut editor, key);
        assert!(editor.completion_popup().is_none());
        assert_eq!(text(&editor), "add(int, char *b);\n");
        let selections = &editor.window().selections;
        let shown = selections.mark_active().is_active();
        let text = text(&editor);
        let region = &text[selections.primary().range()];
        assert_eq!(if shown { region } else { "" }, after, "{key}");
        assert!(editor.snippet_filling());
    }
}

#[test]
fn the_agent_goes_to_no_stop() {
    let (mut d, mut editor) = called();
    for name in [
        "snippet-next",
        "snippet-previous",
        "snippet-quit",
        "new-snippet",
    ] {
        let ran = d.run_for_agent(&mut editor, name, Given::Nothing, Reach::Look);
        assert!(ran.is_err(), "{name} is the person's");
    }
    assert!(editor.snippet_filling());
}

/// [`called`] with `twice(int x)` put in as its first argument, and `keys` after it.
fn inside(keys: &str) -> (Dispatcher, Editor) {
    let (mut d, mut editor) = called();
    send(&mut d, &mut editor, "t w");
    offer(&mut editor, "twice", &["int x"]);
    send(&mut d, &mut editor, "RET");
    assert_eq!(text(&editor), "add(twice(int x), char *b);\n");
    send(&mut d, &mut editor, keys);
    (d, editor)
}

/// Undoing the inner call leaves the argument around it, which still covers the word typed.
#[test]
fn undoing_a_call_in_a_call_gives_the_word_back_to_the_argument() {
    for keys in ["C-z", "5 C-z C-z", "5 TAB C-z C-z"] {
        let (mut d, mut editor) = inside(keys);
        assert_eq!(text(&editor), "add(tw, char *b);\n", "{keys}");
        assert_eq!(cursor(&editor), 6);
        assert!(editor.snippet_filling(), "{keys}");
        // On and back: the argument is the word, all of it.
        send(&mut d, &mut editor, "TAB S-TAB");
        let range = editor.window().selections.primary().range();
        assert_eq!(&text(&editor)[range], "tw", "{keys}");
        send(&mut d, &mut editor, "3 TAB s TAB");
        assert_eq!(text(&editor), "add(3, s);\n", "{keys}");
        assert!(!editor.snippet_filling());
    }
    // Once more, the first call goes too.
    let (_, editor) = inside("C-z C-z C-z");
    assert_eq!(text(&editor), "ad;\n");
    assert!(!editor.snippet_filling());
}

#[test]
fn redoing_a_call_in_a_call_leaves_it_in_the_argument() {
    let (mut d, mut editor) = inside("C-z");
    editor.redo().unwrap();
    assert_eq!(text(&editor), "add(twice(int x), char *b);\n");
    send(&mut d, &mut editor, "TAB S-TAB 3");
    assert_eq!(text(&editor), "add(3, char *b);\n");
}

/// The closer typed at the inner call's last argument steps over that call's own, and the outer one
/// goes on.
#[test]
fn the_inner_closer_is_stepped_over_and_the_outer_call_goes_on() {
    for (keys, text_then, at) in [
        ("5 )", "add(twice(5), char *b);\n", 12),
        (")", "add(twice(), char *b);\n", 11),
    ] {
        let (mut d, mut editor) = inside(keys);
        assert_eq!((text(&editor), cursor(&editor)), (text_then.into(), at));
        assert!(editor.snippet_filling(), "{keys}");
        send(&mut d, &mut editor, "TAB s )");
        assert!(text(&editor).ends_with(", s);\n"), "{}", text(&editor));
        assert!(!editor.snippet_filling());
    }
    // In the last argument, two closers go past both.
    let (mut d, mut editor) = called();
    send(&mut d, &mut editor, "1 TAB t w");
    offer(&mut editor, "twice", &["int x"]);
    send(&mut d, &mut editor, "RET 5 ) )");
    assert_eq!(text(&editor), "add(1, twice(5));\n");
    assert_eq!(cursor(&editor), 16);
    assert!(!editor.snippet_filling());
}

#[test]
fn past_a_call_in_a_call_one_can_type_on_before_the_next_argument() {
    let (_, editor) = inside("5 TAB SPC + SPC 1 TAB s TAB");
    assert_eq!(text(&editor), "add(twice(5) + 1, s);\n");
    assert!(!editor.snippet_filling());
    let (_, editor) = inside("5 C-g");
    assert!(!editor.snippet_filling(), "both");
}

/// `line` twice with a cursor at the end of each, and a call of `add` put in at both.
fn called_at_two() -> (Dispatcher, Editor) {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.c", "ad;\nad;\n"));
    let id = editor.window().buffer();
    editor.set_buffer_mode(id, oso_core::buffer::Mode::C);
    let mut dispatcher = Dispatcher::new();
    send(&mut dispatcher, &mut editor, "C-f C-f C->");
    assert_eq!(editor.window().selections.len(), 2);
    offer(&mut editor, "add", &["int a", "int b"]);
    send(&mut dispatcher, &mut editor, "RET");
    (dispatcher, editor)
}

#[test]
fn at_several_cursors_the_keys_fill_in_every_copy() {
    for (keys, line, cursors) in [
        ("5 TAB 6 TAB", "add(5, 6);", 2),
        ("5 TAB 6 ) .", "add(5, 6).;", 2),
        ("( x ) TAB \"", "add((x), \"\");", 2),
        ("5 TAB S-TAB 7", "add(7, int b);", 2),
        ("5 DEL TAB DEL", "add(, );", 2),
        ("5 C-g 1", "add(51, int b);", 2),
        ("5 C-g C-g 1", "", 1),
    ] {
        let (mut dispatcher, mut editor) = called_at_two();
        send(&mut dispatcher, &mut editor, keys);
        if !line.is_empty() {
            assert_eq!(text(&editor), format!("{line}\n{line}\n"), "{keys}");
        }
        assert_eq!(editor.window().selections.len(), cursors, "{keys}");
    }
}

#[test]
fn undo_goes_back_in_every_copy_at_once() {
    let (mut dispatcher, mut editor) = called_at_two();
    send(&mut dispatcher, &mut editor, "5 TAB 6");
    send(&mut dispatcher, &mut editor, "C-z");
    assert_eq!(text(&editor), "add(5, int b);\nadd(5, int b);\n");
    send(&mut dispatcher, &mut editor, "C-z C-z");
    assert_eq!(text(&editor), "ad;\nad;\n");
    assert_eq!(editor.window().selections.len(), 2);
    assert!(!editor.snippet_filling());
}
