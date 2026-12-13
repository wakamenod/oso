//! The tests of `[[browser.own_extensions]]` (ADR 0311).
//!
//! Must not depend on: the file system.

use super::{MOST_OWN, OwnExtension, is_id, is_package};
use crate::config::tests::{Fixture, messages};

const ID: &str = "mkloblkloejdobchdalfekajpjeopmab";

fn parsed(text: &str) -> (Option<Vec<OwnExtension>>, String) {
    let loaded = Fixture::new().parse(text);
    let said = messages(&loaded).join("\n");
    (loaded.settings.browser.own_extensions, said)
}

fn entry(name: &str, id: &str, package: &str) -> String {
    format!(
        "[[browser.own_extensions]]\nname = \"{name}\"\nid = \"{id}\"\npackage = \"{package}\"\n"
    )
}

#[test]
fn an_entry_names_a_name_an_id_and_a_package_and_agent_pages_is_off_unless_said() {
    assert_eq!(parsed(""), (None, String::new()));
    let (own, said) = parsed(&entry("my-tool", ID, "~/dev/my tool/t.crx"));
    assert_eq!(said, "");
    assert_eq!(
        own,
        Some(vec![OwnExtension {
            name: "my-tool".into(),
            id: ID.into(),
            package: "~/dev/my tool/t.crx".into(),
            agent_pages: false,
        }])
    );
    let (own, said) = parsed(&format!(
        "{}agent_pages = true\n",
        entry("t", ID, "/a/t.crx")
    ));
    assert_eq!(said, "");
    assert!(own.unwrap()[0].agent_pages);
}

#[test]
fn a_broken_entry_is_said_and_skipped_and_the_others_stay() {
    let other = "abcdefghijklmnopabcdefghijklmnop";
    for (text, says) in [
        (entry("my tool", ID, "/a.crx"), "name takes ASCII letters"),
        (
            entry("ublock-origin-lite", ID, "/a.crx"),
            "none of oso's extensions' names",
        ),
        (entry("t", "ABC", "/a.crx"), "id takes the 32 letters"),
        (
            entry("t", &"q".repeat(32), "/a.crx"),
            "id takes the 32 letters",
        ),
        (entry("t", ID, "a.crx"), "package takes an absolute path"),
        (entry("t", ID, "~a.crx"), "package takes an absolute path"),
        (
            entry("t", ID, "/a\\tb.crx"),
            "package takes an absolute path",
        ),
        (
            entry("t", ID, "/a\\nb.crx"),
            "package takes an absolute path",
        ),
        (
            "[[browser.own_extensions]]\nname = \"t\"\nid = \"x\"\n".to_owned(),
            "id takes",
        ),
        (
            "[[browser.own_extensions]]\nname = \"t\"\n".to_owned(),
            "is skipped: it has no id, no package",
        ),
        (
            format!("{}agent_pages = \"yes\"\n", entry("t", ID, "/a.crx")),
            "agent_pages takes true or false",
        ),
        (
            format!("{}colour = 1\n", entry("t", ID, "/a.crx")),
            "unknown name \"colour\"",
        ),
    ] {
        let text = format!("{text}{}", entry("good", other, "/g.crx"));
        let (own, said) = parsed(&text);
        assert!(said.contains(says), "{text:?}: {said}");
        let names: Vec<String> = own
            .unwrap_or_default()
            .into_iter()
            .map(|o| o.name)
            .collect();
        // A table with an unknown key is still taken; any other problem skips it.
        if says.starts_with("unknown") {
            assert_eq!(names, ["t", "good"], "{text:?}");
        } else {
            assert_eq!(names, ["good"], "{text:?}");
        }
    }
}

#[test]
fn a_value_that_is_no_list_of_tables_names_none() {
    let (own, said) = parsed("[browser]\nown_extensions = 3\n");
    assert_eq!(own, Some(Vec::new()));
    assert!(
        said.contains("takes tables of name, id and package, not a number"),
        "{said}"
    );
}

#[test]
fn each_name_and_id_once_and_at_most_four() {
    let ids = [
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
        "cccccccccccccccccccccccccccccccc",
        "dddddddddddddddddddddddddddddddd",
        "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee",
    ];
    let mut text = entry("a", ids[0], "/a.crx");
    text += &entry("a", ids[1], "/b.crx");
    text += &entry("b", ids[0], "/b.crx");
    for (i, id) in ids.iter().enumerate().skip(1) {
        text += &entry(&format!("n{i}"), id, "/n.crx");
    }
    let (own, said) = parsed(&text);
    assert!(
        said.contains("\"a\" is skipped: another has its name or id"),
        "{said}"
    );
    assert!(said.contains("\"b\" is skipped"), "{said}");
    assert!(
        said.contains(&format!("takes at most {MOST_OWN}")),
        "{said}"
    );
    let names: Vec<String> = own.unwrap().into_iter().map(|o| o.name).collect();
    assert_eq!(names, ["a", "n1", "n2", "n3"]);
}

#[test]
fn ids_and_packages_as_the_record_keeps_them() {
    assert!(is_id(ID));
    assert!(!is_id(&ID[1..]) && !is_id(&ID.to_uppercase()));
    assert!(is_package("/a b/c.crx") && is_package("~/c.crx"));
    for refused in ["", "c.crx", "~c.crx", "/a\tb", "/a\nb", "/a\u{7f}b"] {
        assert!(!is_package(refused), "{refused:?}");
    }
    assert!(!is_package(&format!("/{}", "a".repeat(1024))));
}
