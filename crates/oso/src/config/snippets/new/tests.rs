//! Tests of a new snippet's file (ADR 0383): its place, its text, and the folders its save may make.
//!
//! Must not depend on: files; these ask about paths and text alone.

use std::path::{Path, PathBuf};

use oso_core::buffer::Mode;
use proptest::prelude::*;

use super::super::snippet_of;
use super::{folders, place, text_of};

const CONFIG: &str = "/c/oso/config.toml";

#[test]
fn a_word_names_its_file_in_the_language_s_folder() {
    let (path, name) = place(Path::new(CONFIG), Mode::Rust, "tfn").unwrap();
    assert_eq!(path, Path::new("/c/oso/snippets/rust/tfn"));
    assert_eq!(name, "rust/tfn");
    let long = "a".repeat(65);
    for word in ["", "->", "a/b", "..", "a b", "caf\u{e9}", long.as_str()] {
        assert!(
            place(Path::new(CONFIG), Mode::Rust, word).is_err(),
            "{word}"
        );
    }
}

#[test]
fn a_save_makes_config_toml_s_folder_the_snippets_and_a_language_s_alone() {
    let made = |file: &str| folders(Path::new(CONFIG), Path::new(file));
    let beside = PathBuf::from("/c/oso");
    let all = beside.join("snippets");
    assert_eq!(made("/c/oso/snippets/todo"), [beside.clone(), all.clone()]);
    assert_eq!(
        made("/c/oso/snippets/rust/tfn"),
        [beside, all.clone(), all.join("rust")]
    );
    for file in [
        "/c/oso/snippets/nothing/tfn",
        "/c/oso/snippets/rust/deep/tfn",
        "/c/oso/snippets/../rust/tfn",
        "/c/oso/other/tfn",
        "/c/oso/config.toml",
        "/p/snippets/rust/tfn",
    ] {
        assert!(made(file).is_empty(), "{file}");
    }
}

/// What the file gives when its snippet is put in.
fn put_in(selected: &str) -> String {
    let own = snippet_of("w", &text_of(selected).unwrap(), Some(Mode::Rust)).unwrap();
    let end = own.text.len();
    let only_the_end = own.stops.iter().flatten().all(|stop| *stop == (end..end));
    assert!(only_the_end, "no places of its own: {selected:?}");
    own.text.into()
}

#[test]
fn text_of_shells_and_php_goes_in_as_it_was() {
    for text in [
        "echo \"${HOME}/$1\" '\\$x' $(ls) $((1 + 2))",
        "$user->name = \"{$user->first}\\n\"; // \\\\ C:\\}",
        "x = 1\n---\ny",
        "ends with \\",
    ] {
        assert_eq!(put_in(text), text);
    }
}

#[test]
fn the_indentation_that_all_lines_have_is_taken_off() {
    let text = |selected| text_of(selected).unwrap();
    assert_eq!(
        text("    if a {\n        b\n\n    }\n"),
        "if a {\n    b\n\n}\n"
    );
    assert_eq!(text("\tif a {\r\n\t\tb\r\n\t}"), "if a {\n\tb\n}\n");
    // A tab and blanks are not the same indentation.
    assert_eq!(text("\ta\n    b"), "\ta\n    b\n");
    assert_eq!(text(" \n\n"), "");
}

#[test]
fn a_text_too_long_for_a_snippet_is_refused() {
    assert!(text_of(&"a".repeat((16 << 10) - 1)).is_ok());
    assert!(text_of(&"$".repeat(9 << 10)).is_err(), "as it is written");
}

proptest! {
    #[test]
    fn any_text_goes_in_as_it_was(text in "[a-c0-9={}$\\\\:|,\" \n-]{0,40}[a-z]") {
        prop_assume!(!text.lines().any(|line| line.starts_with(' ') || line.ends_with(' ')));
        prop_assert_eq!(put_in(&text), text);
    }
}
