//! Tests of an item's name alone (ADR 0379): by its key, and after a `&` that takes an address.
//!
//! Must not depend on: the host or its servers; these drive the editor alone.

use super::super::insert::tests::{at, item, open, selected, text};
use super::super::{COMPLETION_POPUP_NAMED_COLUMNS, CompletionPopupItem, CompletionPopupKind};
use super::*;

fn of_kind(kind: CompletionPopupKind, item: CompletionPopupItem) -> CompletionPopupItem {
    CompletionPopupItem { kind, ..item }
}

fn twice() -> CompletionPopupItem {
    of_kind(
        CompletionPopupKind::Function,
        item("twice", "twice(«int x»)"),
    )
}

#[test]
fn its_key_puts_in_the_name_and_a_template_whole() {
    let mut editor = at("  ad|");
    assert!(!editor.completion_popup_names(), "no popup");
    assert_eq!(editor.completion_popup_insert_name(), Err(None));
    open(&mut editor, false, vec![item("add", "add(«int a»)")]).unwrap();
    assert!(editor.completion_popup_names());
    editor.completion_popup_insert_name().unwrap();
    assert_eq!(text(&editor), "  add");
    assert!(!editor.snippet_filling());

    // One with nothing to fill in too, and a name that is all of an item goes in as it is.
    for (marked, names, after) in [("clear()", true, "clear"), ("clear", false, "clear")] {
        let mut editor = at("cl|");
        open(&mut editor, false, vec![item("clear", marked)]).unwrap();
        assert_eq!(editor.completion_popup_names(), names);
        editor.completion_popup_insert_name().unwrap();
        assert_eq!(text(&editor), after);
    }

    let mut editor = at("wh|");
    let template = of_kind(
        CompletionPopupKind::Template,
        item("while", "while («condition») {}"),
    );
    open(&mut editor, false, vec![template]).unwrap();
    assert!(!editor.completion_popup_names());
    editor.completion_popup_insert_name().unwrap();
    assert_eq!(text(&editor), "while (condition) {}");
    assert_eq!(selected(&editor), "condition");
}

#[test]
fn a_function_after_a_c_ampersand_goes_in_by_its_name() {
    for (before, name) in [
        ("&", true),
        ("each(&", true),
        ("each(a, & ", true),
        ("f = &", true),
        ("return &", true),
        ("a && &", true),
        ("{ &", true),
        ("each(&ns::", true),
        ("each(&ns::Of::", true),
        ("each(\n    &", true),
        ("a &", false),
        ("a & ", false),
        ("f(a) &", false),
        ("a &&", false),
        ("if (a && ", false),
        ("myreturn &", false),
        ("each(", false),
        ("ns::", false),
    ] {
        let mut editor = at(&format!("{before}twi|"));
        open(&mut editor, false, vec![twice()]).unwrap();
        // With the name alone put in anyway, the key has nothing of its own to do.
        assert_eq!(editor.completion_popup_names(), !name, "{before:?}");
        editor.completion_popup_insert().unwrap();
        let after = if name { "twice" } else { "twice(int x)" };
        assert_eq!(text(&editor), format!("{before}{after}"));
        assert_eq!(editor.snippet_filling(), !name, "{before:?}");
    }
    // A method keeps its call, as `&v.front()` does; another language has no such `&`.
    let mut editor = at("&fro|");
    open(&mut editor, false, vec![item("front", "front(«int x»)")]).unwrap();
    editor.completion_popup_insert().unwrap();
    assert_eq!(text(&editor), "&front(int x)");
    let mut editor = at("&twi|");
    let id = editor.window().buffer();
    assert!(editor.set_buffer_mode(id, Mode::Rust));
    open(&mut editor, false, vec![twice()]).unwrap();
    editor.completion_popup_insert().unwrap();
    assert_eq!(text(&editor), "&twice(int x)");
}

#[test]
fn what_is_too_far_before_the_name_is_not_guessed() {
    let blanks = |count: usize| format!("&{}twi|", " ".repeat(count));
    for (count, after) in [(BEFORE_BYTES_MAX, "(int x)"), (BEFORE_BYTES_MAX - 1, "")] {
        let mut editor = at(&blanks(count));
        open(&mut editor, false, vec![twice()]).unwrap();
        editor.completion_popup_insert().unwrap();
        assert!(
            text(&editor).ends_with(&format!(" twice{after}")),
            "{count}"
        );
    }
}

#[test]
fn a_popup_with_a_name_to_put_in_alone_has_a_row_for_its_key() {
    let shown = |items: Vec<CompletionPopupItem>| {
        let mut editor = at("a|");
        open(&mut editor, false, items).unwrap();
        let mut screen = crate::window::Screen::default();
        editor.screen_of(editor.window().id(), &mut screen);
        let regions = editor.completion_popup_regions(&screen).unwrap();
        (
            regions.inner.rows,
            regions.keys_row(),
            regions.inner.columns,
        )
    };
    let plain = || item("aa", "aa");
    let (rows, key, columns) = shown(vec![plain(), item("ab", "ab()")]);
    assert_eq!((rows, columns), (2, COMPLETION_POPUP_NAMED_COLUMNS));
    assert!(key.is_some());
    let (rows, key, columns) = shown(vec![plain(), item("ab", "ab")]);
    assert_eq!((rows, key, columns), (2, None, 2));
}
