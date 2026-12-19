//! Scenario tests of the transposes with their keys, through the [`Dispatcher`] (ADR 0190,
//! step 9): `C-t`, `M-t` and `C-x C-t`, with counts, 0 and several cursors.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU; these run on every OS with no
//! window.

use super::motion_tests::{at, cursors, send, text};

#[test]
fn every_key_runs_its_transpose() {
    // Each key, the text, where the cursor starts, the text after and where it goes.
    let cases: &[(&str, &str, usize, &str, usize)] = &[
        ("C-t", "abc", 1, "bac", 2),
        ("C-t", "ab\ncd", 2, "ba\ncd", 2),
        ("M-t", "foo bar", 1, "bar foo", 7),
        ("C-x C-t", "aa\nbb\n", 4, "bb\naa\n", 6),
    ];
    for &(keys, before, from, after, to) in cases {
        let (mut d, mut editor) = at(before, &[from]);
        send(&mut d, &mut editor, keys);
        assert_eq!(
            (text(&editor), cursors(&editor)),
            (after.into(), vec![to]),
            "{keys}"
        );
    }
}

#[test]
fn counts_reach_the_transposes() {
    let (mut d, mut editor) = at("a b c", &[1]);
    send(&mut d, &mut editor, "M-2 M-t");
    assert_eq!((text(&editor), cursors(&editor)), ("b c a".into(), vec![5]));
    send(&mut d, &mut editor, "C-u - C-t");
    assert_eq!((text(&editor), cursors(&editor)), ("b ca ".into(), vec![4]));
    let (mut d, mut editor) = at("a\nb\nc\n", &[4]);
    send(&mut d, &mut editor, "C-SPC M-< C-u 0 C-x C-t");
    assert_eq!(text(&editor), "c\nb\na\n");
    // With an argument, `C-t` at a line's end drags the character before point on.
    let (mut d, mut editor) = at("ab\ncd", &[2]);
    send(&mut d, &mut editor, "C-u 1 C-t");
    assert_eq!(
        (text(&editor), cursors(&editor)),
        ("a\nbcd".into(), vec![3])
    );
}

#[test]
fn several_cursors_transpose_at_once() {
    let (mut d, mut editor) = at("ab\ncd\nef", &[1, 4, 7]);
    send(&mut d, &mut editor, "C-t");
    assert_eq!(text(&editor), "ba\ndc\nfe");
    assert_eq!(cursors(&editor), [2, 5, 8]);
}
