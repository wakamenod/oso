//! The tests of `[sql]` in [`parse`](super::parse): the default dialect, the directories' own, and
//! what is said of a bad entry (ADR 0348).
//!
//! Must not depend on: `app`, `dispatch` or the file system; these run on strings alone.

use std::path::Path;

use oso_core::buffer::SqlDialect;

use super::sql::Sql;
use super::tests::{Fixture, messages};

fn absolute() -> &'static str {
    if cfg!(windows) { "C:/src" } else { "/srv/src" }
}

#[test]
fn nothing_set_gives_no_dialect() {
    let f = Fixture::new();
    for text in ["", "[sql]\n", "[sql.projects]\n"] {
        let loaded = f.parse(text);
        assert_eq!(messages(&loaded), Vec::<String>::new());
        assert_eq!(loaded.settings.sql, Sql::default());
    }
}

#[test]
fn the_default_and_the_directories_are_kept_and_home_is_joined_when_used() {
    let f = Fixture::new();
    let loaded = f.parse(&format!(
        "[sql]\ndialect = \"postgres\"\n[sql.projects]\n\"~/app\" = \"sqlite\"\n\"{}\" = \"mariadb\"\n",
        absolute()
    ));
    assert_eq!(messages(&loaded), Vec::<String>::new());
    let sql = &loaded.settings.sql;
    let home = Path::new(absolute()).join("me");
    let dialects = sql.dialects(Some(&home));
    let of = |path: &Path| dialects.of(Some(path));
    assert_eq!(of(&home.join("app/a.sql")), Some(SqlDialect::Sqlite));
    assert_eq!(of(&home.join("b/a.sql")), Some(SqlDialect::MariaDb));
    assert_eq!(dialects.of(None), Some(SqlDialect::Postgres));
    // With no home, the directory that needs one is left out.
    assert_eq!(sql.dialects(None).projects.len(), 1);
}

#[test]
fn a_bad_entry_is_said_and_the_others_kept() {
    let f = Fixture::new();
    for (entry, said) in [
        (
            "[sql]\ndialect = \"oracle\"",
            "[sql] dialect takes one of postgres, mysql, mariadb, sqlite",
        ),
        ("[sql]\ndialect = 1", "[sql] dialect takes one of"),
        ("[sql]\nflavour = \"x\"", "flavour"),
        (
            "[sql.projects]\n\"src\" = \"mysql\"",
            "[sql.projects] takes an absolute path",
        ),
        (
            "[sql.projects]\n\"~/a/../b\" = \"mysql\"",
            "[sql.projects] takes paths with no `..`",
        ),
        (
            "[sql.projects]\n\"~/a\" = \"db2\"",
            "[sql.projects] takes one of",
        ),
    ] {
        let table = if entry.contains("projects") {
            ""
        } else {
            "[sql.projects]\n"
        };
        let loaded = f.parse(&format!("{entry}\n{table}\"~/kept\" = \"sqlite\"\n"));
        let messages = messages(&loaded);
        assert_eq!(messages.len(), 1, "{entry}: {messages:?}");
        assert!(messages[0].contains(said), "{entry}: {messages:?}");
        assert_eq!(
            loaded.settings.sql.projects,
            [("~/kept".to_owned(), SqlDialect::Sqlite)],
            "{entry}"
        );
    }
}
