//! Tests of typing in pairs in OCaml (ADR 0378).
//!
//! Must not depend on: `command` or `keymap`.

use super::tests::{after, editor_in, marked, typed};
use crate::buffer::Mode;

/// A `'` may end a name or start a type variable, a `` ` `` starts a variant, and `*` in an empty `()`
/// makes a comment, but not in a string (ADR 0378).
#[test]
fn ocaml_pairs_its_quotes_and_its_comments() {
    for (before, keys, expected) in [
        ("|", "'", "'|"),
        ("|", "`", "`|"),
        ("f |", "\"", "f \"|\""),
        ("|", "(*", "(* | *)"),
        ("(|) (|)", "*", "(* | *) (* | *)"),
        ("( |)", "*", "( *|)"),
        ("(|", "*", "(*|"),
        ("\"(|)\"", "*", "\"(*|)\""),
        ("(* (|) *)", "*", "(* (* | *) *)"),
        ("a |", "*", "a *|"),
    ] {
        assert_eq!(after(Mode::Ocaml, before, keys), expected, "{before:?}");
    }
    assert_eq!(after(Mode::Rust, "|", "(*"), "(*|)");
    let (mut editor, id) = editor_in(Mode::Ocaml, "(|)");
    assert!(typed(&mut editor, '*'));
    editor.undo().unwrap();
    assert_eq!(marked(&editor, id), "(|)");
}
