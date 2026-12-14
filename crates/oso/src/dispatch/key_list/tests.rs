//! The key list through the [`Dispatcher`](super::Dispatcher) (ADR 0117, step 6): what it
//! lists after a prefix, when it shows and goes, `C-h`'s question and its pages, labels, and
//! what a recording keeps of it.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU; the host's delay is a call.

use std::time::{Duration, Instant};

use oso_core::editor::{Editor, Status};
use oso_core::key::KeySequence;

use super::KeyListShown;
use crate::dispatch::Dispatcher;
use crate::dispatch::motion_tests::{at, drain, send, text};

fn echo(editor: &Editor) -> String {
    let mut status = Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    status.echo
}

fn shown(d: &Dispatcher) -> std::sync::Arc<KeyListShown> {
    d.key_list().expect("a key list shows")
}

/// The name a key shows with, if the list has it.
fn named<'a>(list: &'a KeyListShown, key: &str) -> Option<(&'a str, bool)> {
    (list.entries().iter())
        .find(|entry| entry.key == key)
        .map(|entry| (entry.name.as_str(), entry.more))
}

#[test]
fn c_h_after_a_prefix_shows_its_keys_at_once_and_a_command_closes_it() {
    let (mut d, mut editor) = at("a\n", &[0]);
    send(&mut d, &mut editor, "C-x");
    assert!(d.key_list().is_none(), "not before its delay");
    assert!(d.key_list_waits(&editor));
    send(&mut d, &mut editor, "C-h");
    let list = shown(&d);
    assert_eq!(named(&list, "C-f"), Some(("find-file", false)));
    assert_eq!(named(&list, "r"), Some(("+prefix", true)));
    assert_eq!(named(&list, "C-h"), None, "an unbound key is not listed");
    assert_eq!(echo(&editor), "C-x-", "the prefix still waits");
    // Plain keys first, then `C-`, then `M-`.
    let classes: Vec<u8> = (list.entries().iter())
        .map(|entry| match entry.key.as_bytes() {
            [b'C', b'-', ..] => 1,
            [b'M', b'-', ..] => 2,
            _ => 0,
        })
        .collect();
    assert!(classes.is_sorted(), "{:?}", list.entries());
    send(&mut d, &mut editor, "h");
    assert!(d.key_list().is_none(), "the prefix ended");
    assert!(!d.key_list_waits(&editor));
}

#[test]
fn its_delay_shows_it_and_a_further_prefix_replaces_it() {
    let (mut d, mut editor) = at("a\n", &[0]);
    assert!(!d.show_key_list(&editor), "no prefix waits");
    send(&mut d, &mut editor, "C-x");
    assert!(d.show_key_list(&editor));
    assert!(!d.show_key_list(&editor), "once");
    send(&mut d, &mut editor, "r");
    let list = shown(&d);
    assert_eq!(named(&list, "s"), Some(("copy-to-register", false)));
    assert_eq!(named(&list, "C-f"), None);
    send(&mut d, &mut editor, "C-g");
    assert!(d.key_list().is_none());
}

#[test]
fn c_h_while_it_shows_asks_and_n_and_p_go_round_its_pages() {
    let (mut d, mut editor) = at("a\n", &[0]);
    send(&mut d, &mut editor, "C-x C-h C-h");
    assert!(
        echo(&editor).starts_with("C-x- C-h: n next page"),
        "{}",
        echo(&editor)
    );
    send(&mut d, &mut editor, "n");
    assert_eq!(shown(&d).page(3), 1);
    assert_eq!(echo(&editor), "C-x-", "one answer ends the question");
    send(&mut d, &mut editor, "C-h p C-h p");
    assert_eq!(shown(&d).page(3), 2, "back past the first");
    // Any other key goes on as usual, after the prefix.
    send(&mut d, &mut editor, "C-h h");
    assert!(d.key_list().is_none());
    assert_eq!(echo(&editor), "Mark set", "C-x h ran");
}

#[test]
fn u_takes_back_the_prefixs_last_key() {
    let (mut d, mut editor) = at("a\n", &[0]);
    send(&mut d, &mut editor, "C-x r C-h C-h u");
    assert_eq!(named(&shown(&d), "C-f"), Some(("find-file", false)));
    assert_eq!(echo(&editor), "C-x-");
    send(&mut d, &mut editor, "C-h u");
    assert!(d.key_list().is_none(), "no prefix is left");
    assert_eq!(echo(&editor), "");
}

#[test]
fn a_label_names_a_prefix() {
    let (mut d, mut editor) = at("a\n", &[0]);
    let keys = "C-x r".parse::<KeySequence>().unwrap().0;
    d.set_key_list(true, vec![(keys, "registers".to_owned())]);
    send(&mut d, &mut editor, "C-x C-h");
    assert_eq!(named(&shown(&d), "r"), Some(("+registers", true)));
}

#[test]
fn turned_off_none_shows_and_c_h_goes_on_as_a_key() {
    let (mut d, mut editor) = at("a\n", &[0]);
    d.set_key_list(false, Vec::new());
    send(&mut d, &mut editor, "C-x");
    assert!(!d.key_list_waits(&editor));
    assert!(!d.show_key_list(&editor));
    send(&mut d, &mut editor, "C-h");
    assert!(d.key_list().is_none());
    assert!(
        echo(&editor).contains("C-x C-h is undefined"),
        "{}",
        echo(&editor)
    );
}

#[test]
fn a_prompt_closes_it() {
    let (mut d, mut editor) = at("a\n", &[0]);
    send(&mut d, &mut editor, "C-x C-h C-f");
    assert!(editor.prompt().is_some());
    assert!(d.key_list().is_none());
    send(&mut d, &mut editor, "C-g");
}

#[test]
fn a_recording_keeps_none_of_its_keys() {
    let (mut d, mut editor) = at("\n", &[0]);
    send(&mut d, &mut editor, "C-x ( C-x C-h C-h n u x C-x )");
    assert_eq!(text(&editor), "x\n");
    send(&mut d, &mut editor, "C-x e");
    let until = Instant::now() + Duration::from_secs(10);
    while editor.macro_replaying() {
        d.replay(&mut editor, until);
        drain(&mut editor);
    }
    assert_eq!(
        text(&editor),
        "xx\n",
        "the replay typed x and stopped at nothing"
    );
}
