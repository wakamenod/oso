//! The tests of `[editing]` in [`parse`](super::parse): `auto-pair`, and what is reported of a
//! bad value or another name (ADR 0218).
//!
//! Must not depend on: `app`, `dispatch` or the file system; these run on strings alone.

use super::tests::{Fixture, messages};

#[test]
fn auto_pair_is_read_from_editing_and_bad_values_are_reported() {
    let f = Fixture::new();
    let loaded = f.parse("[editing]\nauto-pair = false\n");
    assert!(messages(&loaded).is_empty());
    assert_eq!(loaded.settings.editing.auto_pair, Some(false));
    let loaded = f.parse("[editing]\nauto-pair = \"yes\"\npairs = true\n");
    assert_eq!(loaded.settings.editing.auto_pair, None);
    assert_eq!(messages(&loaded).len(), 2, "{:?}", messages(&loaded));
    assert!(messages(&loaded)[1].contains("unknown name \"pairs\" in [editing]"));
}
