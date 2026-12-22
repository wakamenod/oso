//! The tests of `*Browser extensions*` (ADR 0311).
//!
//! Must not depend on: the file system or CEF.

use std::path::{Path, PathBuf};

use oso_browser::extensions::{Loaded, Own, Source};

use super::{Now, listing};

const ID: &str = "mkloblkloejdobchdalfekajpjeopmab";

fn own(name: &str) -> Own {
    Own::new(name, ID, Path::new("/k/t.crx")).unwrap()
}

fn loaded(title: &str, source: Source) -> Loaded {
    Loaded {
        title: title.to_owned(),
        id: ID.to_owned(),
        version: "0.4.1".to_owned(),
        dir: PathBuf::from("/x"),
        pages: Vec::new(),
        source,
        first: None,
    }
}

#[test]
fn a_loaded_own_extension_shows_its_path_hash_and_reach_and_a_pinned_one_its_store() {
    let all = [
        loaded("Pinned", Source::Pinned),
        loaded(
            "my-tool",
            Source::Own {
                package: PathBuf::from("/k/t.crx"),
                sha256: [0xab; 32],
                reach: vec!["storage".to_owned(), "*://*/*".to_owned()],
            },
        ),
    ];
    let text = listing(&Now::Loaded(&all), &[], &[], &[]);
    assert!(text.contains("\nPinned 0.4.1\n  ID mkloblkloejdobchdalfekajpjeopmab\n  From the Chrome Web Store, as oso pins it\n"), "{text}");
    assert!(text.contains("\nmy-tool 0.4.1 (own)\n"), "{text}");
    assert!(
        text.contains("  From /k/t.crx, signed with your key alone\n"),
        "{text}"
    );
    assert!(
        text.contains(&format!("  SHA-256 {}\n", "ab".repeat(32))),
        "{text}"
    );
    assert!(text.contains("  May reach storage, *://*/*\n"), "{text}");
    assert!(!text.contains("left out"), "{text}");
}

#[test]
fn before_the_start_it_lists_what_would_load_what_waits_and_what_was_left_out() {
    let names = ["ublock-origin-lite".to_owned()];
    let refused = ["other was not loaded: you did not say y to it".to_owned()];
    let text = listing(
        &Now::Before(&names),
        &[own("mine")],
        &[own("new")],
        &refused,
    );
    assert!(
        text.starts_with("The browser has not started. Its start would load:\n"),
        "{text}"
    );
    assert!(
        text.contains("\nublock-origin-lite\n  From the Chrome Web Store\n"),
        "{text}"
    );
    assert!(text.contains("\nmine (own)\n  ID "), "{text}");
    assert!(
        text.contains("\nnew (own), once you say y to it\n"),
        "{text}"
    );
    assert!(
        text.ends_with(
            "Your own extensions left out:\n\n  other was not loaded: you did not say y to it\n"
        ),
        "{text}"
    );
}

#[test]
fn none_and_a_failed_load_are_said() {
    let text = listing(&Now::Before(&[]), &[], &[], &[]);
    assert!(text.ends_with("\n  None.\n"), "{text}");
    let text = listing(&Now::Loaded(&[]), &[], &[], &[]);
    assert!(text.ends_with("\n  None.\n"), "{text}");
    let text = listing(&Now::Failed("no framework"), &[], &[], &[]);
    assert_eq!(text, "The browser did not load: no framework\n");
}
