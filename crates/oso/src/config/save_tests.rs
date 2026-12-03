//! The tests of `[save]` in [`parse`](super::parse): `trim-whitespace`'s three values, and
//! what is reported of another (ADR 0113).
//!
//! Must not depend on: `app`, `dispatch` or the file system; these run on strings alone.

use oso_core::editor::TrimOnSave;

use super::tests::{Fixture, messages};

#[test]
fn trim_whitespace_takes_true_false_or_all() {
    let f = Fixture::new();
    for (value, expected) in [
        ("true", TrimOnSave::Edited),
        ("false", TrimOnSave::Off),
        ("\"all\"", TrimOnSave::All),
    ] {
        let loaded = f.parse(&format!("[save]\ntrim-whitespace = {value}\n"));
        assert_eq!(messages(&loaded), Vec::<String>::new(), "{value}");
        assert_eq!(
            loaded.settings.save.trim_whitespace,
            Some(expected),
            "{value}"
        );
    }
    // Any other string is refused with its line, as ASCII case is not ignored.
    let loaded = f.parse("[save]\ntrim-whitespace = \"All\"\n");
    assert_eq!(
        messages(&loaded),
        [r#"2:19: [save] trim-whitespace takes true, false or "all", not "All""#,]
    );
    assert_eq!(loaded.settings.save.trim_whitespace, None);
}
