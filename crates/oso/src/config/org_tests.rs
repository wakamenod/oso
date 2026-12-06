//! The tests of `[org]` in [`parse`](super::parse): `startup-indented`, `modern`,
//! `src-content-indentation`, `hide-emphasis-markers` and `link-descriptive`, and what is
//! reported of a bad value or another name (ADR 0237, ADR 0240, ADR 0242, ADR 0244).
//!
//! Must not depend on: `app`, `dispatch` or the file system; these run on strings alone.

use super::tests::{Fixture, messages};

#[test]
fn startup_indented_is_read_from_org_and_bad_values_are_reported() {
    let f = Fixture::new();
    assert_eq!(f.parse("").settings.org.startup_indented, None);
    let loaded = f.parse("[org]\nstartup-indented = true\n");
    assert!(messages(&loaded).is_empty());
    assert_eq!(loaded.settings.org.startup_indented, Some(true));
    let loaded = f.parse("[org]\nstartup-indented = 1\nindented = true\n");
    assert_eq!(loaded.settings.org.startup_indented, None);
    assert_eq!(messages(&loaded).len(), 2, "{:?}", messages(&loaded));
    assert!(messages(&loaded)[1].contains("unknown name \"indented\" in [org]"));
}

#[test]
fn modern_is_read_from_org_and_a_bad_value_is_reported() {
    let f = Fixture::new();
    assert_eq!(f.parse("").settings.org.modern, None);
    let loaded = f.parse("[org]\nmodern = true\n");
    assert!(messages(&loaded).is_empty());
    assert_eq!(loaded.settings.org.modern, Some(true));
    let loaded = f.parse("[org]\nmodern = \"yes\"\n");
    assert_eq!(loaded.settings.org.modern, None);
    assert_eq!(messages(&loaded).len(), 1, "{:?}", messages(&loaded));
}

#[test]
fn src_content_indentation_is_read_from_org_and_bad_values_are_reported() {
    let f = Fixture::new();
    assert_eq!(f.parse("").settings.org.src_content_indentation, None);
    let loaded = f.parse("[org]\nsrc-content-indentation = 0\n");
    assert!(messages(&loaded).is_empty());
    assert_eq!(loaded.settings.org.src_content_indentation, Some(0));
    for bad in ["9", "-1", "\"2\"", "2.0"] {
        let loaded = f.parse(&format!("[org]\nsrc-content-indentation = {bad}\n"));
        assert_eq!(loaded.settings.org.src_content_indentation, None, "{bad}");
        assert_eq!(messages(&loaded).len(), 1, "{bad}: {:?}", messages(&loaded));
        assert!(
            messages(&loaded)[0].contains("from 0 to 8"),
            "{:?}",
            messages(&loaded)
        );
    }
}

#[test]
fn what_org_hides_is_read_from_org_and_bad_values_are_reported() {
    let f = Fixture::new();
    let loaded = f.parse("");
    assert_eq!(loaded.settings.org.hide_emphasis_markers, None);
    assert_eq!(loaded.settings.org.link_descriptive, None);
    let loaded = f.parse("[org]\nhide-emphasis-markers = true\nlink-descriptive = false\n");
    assert!(messages(&loaded).is_empty());
    assert_eq!(loaded.settings.org.hide_emphasis_markers, Some(true));
    assert_eq!(loaded.settings.org.link_descriptive, Some(false));
    let loaded = f.parse("[org]\nhide-emphasis-markers = \"t\"\nlink-descriptive = 0\n");
    assert_eq!(loaded.settings.org.hide_emphasis_markers, None);
    assert_eq!(loaded.settings.org.link_descriptive, None);
    assert_eq!(messages(&loaded).len(), 2, "{:?}", messages(&loaded));
}
