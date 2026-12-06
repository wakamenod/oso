//! The tests of `[org]` in [`parse`](super::parse): `startup-indented` and `modern`, and what is
//! reported of a bad value or another name (ADR 0237, ADR 0240).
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
