//! Tests of typing at the ends of an empty Blade echo (ADR 0372, step 5): `SPC`, `DEL`, whole echoes as
//! a person types them, several cursors, undo, and where nothing of it holds.
//!
//! Must not depend on: `command` or `keymap`; the dispatcher's calls are written out here.

use super::tests::{after, editor_in, marked, typed};
use crate::buffer::{BufferId, Mode, Replacement};
use crate::editor::Editor;

/// Presses `DEL` as the command does, where it finds an empty pair; says whether every cursor did.
fn del(editor: &mut Editor, id: BufferId) -> bool {
    let ranges: Option<Vec<_>> = (editor.window().selections.iter())
        .map(|s| editor.empty_pair_at(s.cursor))
        .collect();
    let Some(ranges) = ranges else {
        return false;
    };
    let edits: Vec<_> = (ranges.into_iter())
        .map(|range| Replacement { range, text: "" })
        .collect();
    editor.begin_undo_group();
    editor.apply_edits(id, &edits).unwrap();
    editor.end_undo_group();
    true
}

#[test]
fn a_space_in_an_empty_echo_goes_on_both_sides() {
    for (before, after_it) in [
        ("{{|}}", "{{ | }}"),
        ("{!!|!!}", "{!! | !!}"),
        ("{!!|}", "{!! | !!}"),
        ("{{{|}}}", "{{{ | }}}"),
        ("@{{|}}", "@{{ | }}"),
        ("é{{|}}é", "é{{ | }}é"),
        // Not next to both ends, or no echo.
        ("{{--|--}}", "{{-- |--}}"),
        ("{{--|}}", "{{-- |}}"),
        ("{{|", "{{ |"),
        ("{{|$x}}", "{{ |$x}}"),
        ("{{$x|}}", "{{$x |}}"),
        ("{{ |}}", "{{  |}}"),
        ("{|}", "{ |}"),
        ("{!!|", "{!! |"),
        ("|", " |"),
    ] {
        assert_eq!(after(Mode::Blade, before, " "), after_it, "{before}");
    }
    for mode in [Mode::Html, Mode::Php, Mode::Vue, Mode::Rust] {
        assert_eq!(after(mode, "{{|}}", " "), "{{ |}}", "{mode:?}");
    }
}

#[test]
fn an_echo_typed_whole_is_what_was_typed() {
    for echo in [
        "{{ $x }}",
        "{{$x}}",
        "{{ $x}}",
        "{{$x }}",
        "{{  $x  }}",
        "{{{ $x }}}",
        "{!! $x !!}",
        "{!!$x!!}",
        "{!! $x!!}",
        "{!!$x !!}",
        "{!! !$x !!}",
        "{!! !!$x !!}",
        "{!!!$x!!}",
        "{{ !$x }}",
        "{{ !!$x }}",
        "{{ $a != $b }}",
        "{!! $a !== $b !!}",
        "{{ $a['b'] }}",
        "{{ f(\"a}\") }}",
        "{{ $o->{$p} }}",
        "{!! f(fn () => [1]) !!}",
        "{{-- a --}}",
        "{{ }}",
        "{!! !!}",
    ] {
        assert_eq!(after(Mode::Blade, "|", echo), format!("{echo}|"), "{echo}");
        let typed_on = format!("<p>{echo}</p>");
        let whole = after(Mode::Blade, "|", &typed_on);
        assert_eq!(whole, format!("{typed_on}|"));
    }
}

#[test]
fn a_closing_brace_takes_only_a_space_that_typing_brought() {
    for (before, after_it) in [
        ("{{ $x| }}", "{{ $x}| }}"),
        ("{!! $x !!| !!}", "{!! $x !!}| !!}"),
    ] {
        assert_eq!(after(Mode::Blade, before, "}"), after_it, "{before}");
    }
}

#[test]
fn del_after_the_space_gives_back_what_was_there() {
    for text in ["{{|}}", "{!!|!!}", "{!!|}", "{{{|}}}"] {
        let (mut editor, id) = editor_in(Mode::Blade, text);
        assert!(typed(&mut editor, ' '), "{text}");
        assert!(del(&mut editor, id), "{text}");
        assert_eq!(marked(&editor, id), text);
    }
    // Spaces that someone wrote go too, but not their `!!`.
    for (text, left) in [("{{ | }}", "{{|}}"), ("{!! | !!}", "{!!|!!}")] {
        let (mut editor, id) = editor_in(Mode::Blade, text);
        assert!(del(&mut editor, id), "{text}");
        assert_eq!(marked(&editor, id), left);
    }
    for (mode, text) in [
        (Mode::Blade, "{{ |$x }}"),
        (Mode::Blade, "{{  | }}"),
        (Mode::Blade, "{{-- | --}}"),
        (Mode::Html, "{{ | }}"),
    ] {
        let (mut editor, id) = editor_in(mode, text);
        assert!(!del(&mut editor, id), "{mode:?} {text}");
    }
}

#[test]
fn each_cursor_has_its_own_in_one_edit() {
    let (mut editor, id) = editor_in(Mode::Blade, "{{|}}\n{!!|}\n{!!|!!}\na|\n");
    let revision = editor.buffer(id).unwrap().revision();
    typed(&mut editor, ' ');
    assert_eq!(marked(&editor, id), "{{ | }}\n{!! | !!}\n{!! | !!}\na |\n");
    assert_eq!(editor.buffer(id).unwrap().revision(), revision + 1);
    editor.undo().unwrap();
    assert_eq!(
        editor.buffer(id).unwrap().text().to_string(),
        "{{}}\n{!!}\n{!!!!}\na\n"
    );
    // Closed again, all in one key each.
    let (mut editor, id) = editor_in(Mode::Blade, "|\n|\n");
    for key in "{!! $x !!}".chars() {
        typed(&mut editor, key);
    }
    assert_eq!(marked(&editor, id), "{!! $x !!}|\n{!! $x !!}|\n");
}

#[test]
fn an_echo_undoes_with_the_typing_around_it() {
    let (mut editor, id) = editor_in(Mode::Blade, "|");
    for key in "{{ $x }}".chars() {
        typed(&mut editor, key);
    }
    editor.undo().unwrap();
    assert_eq!(marked(&editor, id), "|");
}

#[test]
fn nothing_of_it_holds_with_pairs_off() {
    let (mut editor, id) = editor_in(Mode::Blade, "{{|}}");
    editor.set_electric_pair(false);
    assert!(!typed(&mut editor, ' '));
    assert_eq!(marked(&editor, id), "{{ |}}");
    assert_eq!(editor.empty_pair_at(3), None);
}
