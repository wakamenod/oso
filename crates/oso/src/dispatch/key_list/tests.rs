//! The key list through the [`Dispatcher`](super::Dispatcher) (ADR 0117, step 6): what it
//! says after a prefix and in what groups, when it shows and goes, its pages, labels, and what a
//! recording keeps of it; and that each name it has for a command is of one oso has.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU; the host's delay is a call.

use std::time::{Duration, Instant};

use oso_core::editor::{Editor, Status};
use oso_core::key::{KeyPress, KeySequence};
use oso_core::keymap::{Binding, Keymap, display_keys};

use super::{KeyListEntry, KeyListShown};
use crate::bindings::key_names;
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

/// The name a key shows with, if the list has it, and whether it leads to more keys.
fn named<'a>(list: &'a KeyListShown, key: &str) -> Option<(&'a str, bool)> {
    entry(list, key).map(|entry| (entry.name.as_str(), entry.more))
}

/// The entry of `key`, if the list has it.
fn entry<'a>(list: &'a KeyListShown, key: &str) -> Option<&'a KeyListEntry> {
    (list.entries().iter()).find(|entry| entry.keys.iter().any(|listed| listed == key))
}

#[test]
fn c_h_after_a_prefix_shows_its_keys_at_once_and_a_command_closes_it() {
    let (mut d, mut editor) = at("a\n", &[0]);
    send(&mut d, &mut editor, "C-x");
    assert!(d.key_list().is_none(), "not before its delay");
    assert!(d.key_list_waits(&editor));
    send(&mut d, &mut editor, "C-h");
    let list = shown(&d);
    assert_eq!(
        (list.keys(), list.title()),
        ("C-x", "Files, buffers, windows")
    );
    assert_eq!(named(&list, "C-f"), Some(("open file…", false)));
    assert_eq!(named(&list, "r"), Some(("registers", true)));
    assert_eq!(named(&list, "C-h"), None, "an unbound key is not listed");
    assert_eq!(echo(&editor), "C-x-", "the prefix still waits");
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
    assert_eq!(named(&list, "s"), Some(("save text", false)));
    assert_eq!(named(&list, "C-f"), None);
    send(&mut d, &mut editor, "C-g");
    assert!(d.key_list().is_none());
}

#[test]
fn c_h_while_it_shows_turns_to_the_next_page_and_past_the_last_to_the_first() {
    let (mut d, mut editor) = at("a\n", &[0]);
    send(&mut d, &mut editor, "C-x C-h");
    assert_eq!(shown(&d).page(3), 0);
    send(&mut d, &mut editor, "C-h");
    assert_eq!(shown(&d).page(3), 1);
    assert_eq!(echo(&editor), "C-x-", "nothing is asked");
    send(&mut d, &mut editor, "C-h C-h");
    assert_eq!(shown(&d).page(3), 0);
    // Any other key goes on as usual, after the prefix.
    send(&mut d, &mut editor, "C-h h");
    assert!(d.key_list().is_none());
    assert_eq!(echo(&editor), "Mark set", "C-x h ran");
}

#[test]
fn a_further_prefix_starts_on_its_first_page() {
    let (mut d, mut editor) = at("a\n", &[0]);
    send(&mut d, &mut editor, "C-x C-h C-h r");
    let list = shown(&d);
    assert_eq!((list.keys(), list.title()), ("C-x r", "Registers"));
    assert_eq!(list.page(3), 0);
}

#[test]
fn its_keys_say_the_prefix_argument_too() {
    let (mut d, mut editor) = at("a\n", &[0]);
    send(&mut d, &mut editor, "C-u 5 C-x C-h");
    assert_eq!(shown(&d).keys(), "C-u 5 C-x");
}

#[test]
fn its_groups_are_side_by_side_and_in_their_own_order() {
    let (mut d, mut editor) = at("a\n", &[0]);
    send(&mut d, &mut editor, "C-x C-h");
    let list = shown(&d);
    let groups: Vec<_> = (list.entries().chunk_by(|a, b| a.group == b.group))
        .map(|group| group[0].group)
        .collect();
    let mut once = groups.clone();
    once.sort_unstable();
    once.dedup();
    assert_eq!(once.len(), groups.len(), "{groups:?}");
    assert_eq!(groups[0], "Files");
    assert_eq!(groups.last(), Some(&key_names::OTHER));
    let files: Vec<_> = (list.entries().iter())
        .filter(|entry| entry.group == "Files" && !entry.more)
        .map(|entry| entry.name.as_str())
        .take(3)
        .collect();
    assert_eq!(files, ["open file…", "recent file…", "save"]);
}

/// Binds the person's own `keys`, as `[keys.global]` does.
fn bind(d: &mut Dispatcher, keys: &[(&str, &str)]) {
    let user = Keymap::from_table(&d.registry, keys).expect("keys that bind");
    d.set_user_keymap(user);
}

#[test]
fn a_key_of_the_persons_own_is_in_its_commands_group() {
    let (mut d, mut editor) = at("a\n", &[0]);
    bind(&mut d, &[("C-x y", "git-graph"), ("C-x 9", "forward-char")]);
    send(&mut d, &mut editor, "C-x C-h");
    let list = shown(&d);
    let graph = entry(&list, "y").unwrap();
    assert_eq!((graph.name.as_str(), graph.group), ("git graph", "Git"));
    // A command with no short name shows as it is called, with the others.
    let named = entry(&list, "9").unwrap();
    assert_eq!(named.name, "forward-char");
    assert_eq!(named.group, key_names::OTHER);
}

#[test]
fn two_keys_of_one_command_share_an_entry() {
    let (mut d, mut editor) = at("a\n", &[0]);
    bind(&mut d, &[("C-x y", "git-graph"), ("C-x C-y", "git-graph")]);
    send(&mut d, &mut editor, "C-x C-h");
    assert_eq!(entry(&shown(&d), "y").unwrap().keys, ["y", "C-y"]);
}

/// The words after the keys in progress are the list's title, before the list shows and with it
/// turned off; none after an argument alone, or where no list may show (ADR 0301).
#[test]
fn the_words_of_a_pending_prefix_are_its_lists_title() {
    let (mut d, mut editor) = at("a\n", &[0]);
    assert_eq!(d.prefix_words(&editor), "");
    send(&mut d, &mut editor, "C-u 5");
    assert_eq!(d.prefix_words(&editor), "", "an argument is no prefix key");
    send(&mut d, &mut editor, "C-x");
    assert_eq!(d.prefix_words(&editor), "Files, buffers, windows");
    send(&mut d, &mut editor, "p");
    assert_eq!(d.prefix_words(&editor), "Project");
    send(&mut d, &mut editor, "C-g");
    assert_eq!(d.prefix_words(&editor), "");
    let labels = vec![(
        "C-x".parse::<KeySequence>().unwrap().0,
        "My keys".to_owned(),
    )];
    d.set_key_list(false, labels);
    send(&mut d, &mut editor, "C-x");
    assert!(!d.key_list_waits(&editor), "the list is off");
    assert_eq!(d.prefix_words(&editor), "My keys");
    send(&mut d, &mut editor, "C-g M-x C-x");
    assert_eq!(echo(&editor), "C-x-");
    assert_eq!(d.prefix_words(&editor), "", "nor in a prompt, as its list");
}

#[test]
fn a_label_names_a_prefix_its_list_and_a_command() {
    let (mut d, mut editor) = at("a\n", &[0]);
    let keys = |keys: &str| keys.parse::<KeySequence>().unwrap().0;
    let labels = vec![
        (keys("C-x r"), "my registers".to_owned()),
        (keys("C-x C-f"), "visit".to_owned()),
    ];
    d.set_key_list(true, labels);
    send(&mut d, &mut editor, "C-x C-h");
    let list = shown(&d);
    assert_eq!(named(&list, "r"), Some(("my registers", true)));
    let visit = entry(&list, "C-f").unwrap();
    assert_eq!((visit.name.as_str(), visit.group), ("visit", "Files"));
    send(&mut d, &mut editor, "r");
    assert_eq!(shown(&d).title(), "my registers");
}

/// A command that is renamed or goes leaves no name behind it, and each has one name, in one
/// group.
#[test]
fn each_name_is_of_a_command_a_prefix_or_a_menu_oso_has() {
    let (d, _) = at("a\n", &[0]);
    // Only a build with the browser has its commands, its keys and the web menu.
    let browser = cfg!(all(
        feature = "browser",
        target_os = "macos",
        target_arch = "aarch64"
    ));
    let mut seen = Vec::new();
    for [group, command, name] in key_names::commands() {
        assert!(
            d.registry.lookup(command).is_some() || (!browser && command.starts_with("browser-")),
            "{group} names {command}, which is no command"
        );
        assert!(!seen.contains(&command), "{command} has two names");
        assert!(!name.is_empty() && name != command, "{command}");
        seen.push(command);
    }
    let groups: Vec<_> = (0..=key_names::UNNAMED.0).map(key_names::group).collect();
    for [keys, group] in key_names::prefixes() {
        let sequence = keys.parse::<KeySequence>().unwrap().0;
        let prefix = (d.keymaps.all())
            .any(|keymap| matches!(keymap.lookup(&sequence), Some(Binding::Prefix(_))));
        assert!(prefix || (!browser && keys == "g"), "{keys} is no prefix");
        assert!(groups.contains(&group), "{group} is no group");
    }
    for [menu, group] in key_names::menus() {
        let built = menu != "web" || browser;
        assert!(
            d.menus().lookup(menu).is_some() || !built,
            "{menu} is no menu"
        );
        assert!(groups.contains(&group), "{group} is no group");
    }
}

/// A command bound after a prefix by default is given words in `bindings/key_names.rs`, and a
/// prefix its title: only the person's own keys may show a command's bare name.
#[test]
fn each_default_key_after_a_prefix_has_words_and_each_prefix_a_title() {
    let (d, _) = at("a\n", &[0]);
    let mut without = std::collections::BTreeSet::new();
    let mut titled = |keys: &[KeyPress]| {
        for end in 1..keys.len() {
            let prefix = display_keys(&keys[..end]).to_string();
            if key_names::prefix_title(&prefix).is_none() {
                without.insert(format!("{prefix}, a prefix"));
            }
        }
    };
    let mut unnamed = Vec::new();
    for keymap in d.keymaps.all() {
        keymap.bindings(|keys, id| {
            titled(keys);
            let name = d.registry.get(id).unwrap().name;
            if keys.len() > 1 && key_names::command(name).is_none() {
                unnamed.push(format!("{}, {name}", display_keys(keys)));
            }
        });
        keymap.menu_bindings(|keys, id| {
            titled(keys);
            let name = d.menus().get(id).unwrap().name().to_owned();
            if keys.len() > 1 && key_names::menu(&name).is_none() {
                unnamed.push(format!("{}, the menu {name}", display_keys(keys)));
            }
        });
    }
    without.extend(unnamed);
    assert!(
        without.is_empty(),
        "no words in bindings/key_names.rs for: {without:#?}"
    );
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
    send(&mut d, &mut editor, "C-x ( C-x C-h C-h [ x C-x )");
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
