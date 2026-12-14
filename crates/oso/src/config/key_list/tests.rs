//! The tests of `[key-list]` in [`parse`](crate::config::parse): its defaults, each entry, and
//! what is said of a bad one (ADR 0117, step 6).
//!
//! Must not depend on: `app`, `dispatch` or the file system; these run on strings alone.

use std::time::Duration;

use oso_core::key::KeySequence;

use super::KeyList;
use crate::config::tests::{Fixture, messages};

fn keys(text: &str) -> Vec<oso_core::key::KeyPress> {
    text.parse::<KeySequence>().unwrap().0
}

#[test]
fn nothing_set_shows_it_after_a_second_with_no_labels() {
    let f = Fixture::new();
    assert_eq!(f.parse("").settings.key_list, KeyList::default());
    let list = f.parse("[key-list]\n").settings.key_list;
    assert!(list.enabled);
    assert_eq!(list.delay, Duration::from_secs(1));
    assert!(list.labels.is_empty());
}

#[test]
fn each_entry_is_read() {
    let f = Fixture::new();
    let loaded = f.parse(
        "[key-list]\nenabled = false\ndelay = 0.5\n\n[key-list.labels]\n\"C-x 4\" = \"other window\"\n\"C-c a\" = \"agents\"\n",
    );
    assert_eq!(messages(&loaded), Vec::<String>::new());
    let list = loaded.settings.key_list;
    assert!(!list.enabled);
    assert_eq!(list.delay, Duration::from_millis(500));
    assert_eq!(
        list.labels,
        [
            (keys("C-c a"), "agents".to_owned()),
            (keys("C-x 4"), "other window".to_owned()),
        ]
    );
    let whole = f.parse("[key-list]\ndelay = 2\n").settings.key_list;
    assert_eq!(whole.delay, Duration::from_secs(2));
}

#[test]
fn bad_entries_are_said_and_skipped() {
    let f = Fixture::new();
    let loaded = f.parse(
        "[key-list]\ndelay = 11\nenabled = \"yes\"\nsize = 3\n\n[key-list.labels]\n\"C-x <nope>\" = \"x\"\n\"C-x 5\" = 5\n\"C-x 6\" = \"six\"\n",
    );
    let said = messages(&loaded);
    assert_eq!(said.len(), 5, "{said:?}");
    assert!(said[0].contains("[key-list] delay takes a number of seconds from 0 to 10, not 11"));
    assert!(said[1].contains("[key-list] enabled takes true or false"));
    assert!(said[2].contains("unknown name \"size\" in [key-list]"));
    assert!(said[3].contains("is not a key sequence"));
    assert!(said[4].contains("[key-list.labels] takes words for a label, not a number"));
    let list = loaded.settings.key_list;
    assert!(list.enabled);
    assert_eq!(list.delay, Duration::from_secs(1));
    assert_eq!(list.labels, [(keys("C-x 6"), "six".to_owned())]);
}
