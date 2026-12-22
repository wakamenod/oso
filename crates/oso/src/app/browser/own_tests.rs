//! The tests of the person's own extensions' question and record (ADR 0311).
//!
//! Must not depend on: the file system or CEF.

use std::path::Path;
use std::time::{Duration, Instant};

use oso_browser::extensions::{Loaded, Own, Source};

use super::{IDLE, OwnSaid, answered, entry_of, free_at, line, loaded_line, question, unasked};
use crate::config::OwnExtension;

const ID: &str = "mkloblkloejdobchdalfekajpjeopmab";
const OTHER: &str = "abcdefghijklmnopabcdefghijklmnop";

fn own(name: &str, id: &str, package: &str) -> Own {
    Own::new(name, id, Path::new(package)).unwrap()
}

fn entry(name: &str, package: &str) -> OwnExtension {
    OwnExtension {
        name: name.to_owned(),
        id: ID.to_owned(),
        package: package.to_owned(),
        agent_pages: false,
    }
}

#[test]
fn a_package_from_home_is_made_absolute_and_one_oso_may_not_load_is_refused() {
    let home = Path::new("/Users/me");
    let one = entry_of(&entry("my-tool", "~/ext/t.crx"), Some(home)).unwrap();
    assert_eq!(one.package(), Path::new("/Users/me/ext/t.crx"));
    assert_eq!(line(&one), format!("{ID}\t/Users/me/ext/t.crx"));
    assert_eq!(
        entry_of(&entry("my-tool", "/a/t.crx"), None)
            .unwrap()
            .package(),
        Path::new("/a/t.crx")
    );
    assert_eq!(
        entry_of(&entry("my-tool", "~/t.crx"), None),
        Err("~/ needs a home directory".to_owned())
    );
    // A home with a tab in it gives a path the record cannot keep.
    let refused = entry_of(&entry("my-tool", "~/t.crx"), Some(Path::new("/a\tb")));
    assert!(refused.is_err(), "{refused:?}");
}

#[test]
fn only_an_id_at_a_path_the_record_does_not_hold_is_asked_about() {
    let mine = own("mine", ID, "/k/t.crx");
    let moved = own("mine", ID, "/k/new.crx");
    let other = own("other", OTHER, "/k/o.crx");
    let held = [format!("{ID}\t/k/t.crx")];
    assert_eq!(unasked(&[mine.clone(), other.clone()], &held)[..], [other]);
    // The same key at a new path asks again.
    assert_eq!(unasked(std::slice::from_ref(&moved), &held), [moved]);
    assert!(unasked(&[mine], &held).is_empty());
}

#[test]
fn yes_lets_every_one_in_and_no_only_what_the_record_held() {
    let mine = own("mine", ID, "/k/t.crx");
    let other = own("other", OTHER, "/k/o.crx");
    let held = [format!("{ID}\t/k/t.crx")];
    let wanted = vec![mine.clone(), other.clone()];
    assert_eq!(
        answered(wanted.clone(), &held, true),
        (wanted.clone(), Vec::new())
    );
    assert_eq!(answered(wanted, &held, false), (vec![mine], vec![other]));
}

#[test]
fn the_question_names_the_one_its_id_and_path_or_counts_them() {
    let mine = own("mine", ID, "/k/t.crx");
    let other = own("other", OTHER, "/k/o.crx");
    assert_eq!(
        question(std::slice::from_ref(&mine), false),
        format!(
            "config.toml loads your own extension mine ({ID}) from /k/t.crx into every page of \
             yours, 1Password's included. Allow it?"
        )
    );
    let both = [mine, other];
    assert!(question(&both, false).contains("your own extensions mine, other into"));
    assert!(question(&both, true).contains("2 of your own extensions, as *Messages* lists them,"));
}

#[test]
fn the_question_waits_for_the_keyboard_and_a_quiet_moment() {
    let start = Instant::now();
    assert_eq!(free_at(None, Some(start)), None);
    assert_eq!(free_at(Some(start), None), Some(start + IDLE));
    let typed = start + Duration::from_secs(5);
    assert_eq!(free_at(Some(start), Some(typed)), Some(typed + IDLE));
}

#[test]
fn a_loaded_one_is_said_with_its_id_path_hash_and_reach_and_its_refusal_is_told_apart() {
    let package = Path::new("/k/t.crx");
    let one = Loaded {
        title: "my-tool".to_owned(),
        id: ID.to_owned(),
        version: "0.4.1".to_owned(),
        dir: package.to_path_buf(),
        pages: Vec::new(),
        source: Source::Pinned,
        first: None,
    };
    let said = loaded_line(&one, package, &[1; 32], &["storage".to_owned()]);
    assert_eq!(
        said,
        format!(
            "Browser: loaded your own extension my-tool 0.4.1 ({ID}), not from the Chrome Web \
             Store, from /k/t.crx, SHA-256 {}; it may reach storage",
            "01".repeat(32)
        )
    );
    assert!(loaded_line(&one, package, &[1; 32], &[]).ends_with("it may reach nothing"));
    let own = OwnSaid {
        names: vec!["my-tool".to_owned()],
        lines: Vec::new(),
        echo: None,
    };
    assert!(own.refused("my-tool was not loaded: no such file"));
    assert!(!own.refused("my-tool-2 was not loaded: no such file"));
    assert!(!own.refused("uBlock Origin Lite was not loaded: x"));
}
