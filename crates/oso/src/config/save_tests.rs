//! The tests of `[save]` in [`parse`](super::parse): `trim-whitespace`'s and `indent`'s three
//! values, `format`'s modes, and what is reported of another (ADR 0113, ADR 0216, ADR 0343).
//!
//! Must not depend on: `app`, `dispatch` or the file system; these run on strings alone.

use oso_core::buffer::Mode;
use oso_core::editor::{IndentOnSave, TrimOnSave};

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

#[test]
fn indent_takes_true_false_or_all() {
    let f = Fixture::new();
    for (value, expected) in [
        ("true", IndentOnSave::Edited),
        ("false", IndentOnSave::Off),
        ("\"all\"", IndentOnSave::All),
    ] {
        let loaded = f.parse(&format!("[save]\nindent = {value}\n"));
        assert_eq!(messages(&loaded), Vec::<String>::new(), "{value}");
        assert_eq!(loaded.settings.save.indent, Some(expected), "{value}");
    }
    let loaded = f.parse("[save]\nindent = 2\ntrim-whitespace = true\n");
    assert_eq!(
        messages(&loaded),
        [r#"2:10: [save] indent takes true, false or "all", not a number"#,]
    );
    assert_eq!(loaded.settings.save.indent, None);
    // The other key of the table is read all the same.
    assert_eq!(
        loaded.settings.save.trim_whitespace,
        Some(TrimOnSave::Edited)
    );
}

#[test]
fn format_takes_a_list_of_modes_and_an_empty_one_turns_it_off() {
    let f = Fixture::new();
    for (value, expected) in [
        ("[]", vec![]),
        ("[\"dart\", \"go\", \"dart\"]", vec![Mode::Dart, Mode::Go]),
    ] {
        let loaded = f.parse(&format!("[save]\nformat = {value}\n"));
        assert_eq!(messages(&loaded), Vec::<String>::new(), "{value}");
        assert_eq!(loaded.settings.save.format, Some(expected), "{value}");
    }
    // A name that is no mode is skipped, and the others count.
    let loaded = f.parse("[save]\nformat = [\"fundamental\", \"dart\"]\n");
    let said = messages(&loaded);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(
        said[0].starts_with("2:11: [save] format takes rust, "),
        "{said:?}"
    );
    assert_eq!(loaded.settings.save.format, Some(vec![Mode::Dart]));
    let loaded = f.parse("[save]\nformat = true\n");
    let said = messages(&loaded);
    assert!(
        said[0].contains("[save] format takes a list of modes"),
        "{said:?}"
    );
    assert_eq!(loaded.settings.save.format, None, "the default stays");
}
