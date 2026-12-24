//! SQL's dialects: their names, the one a file's extension says, and those the person's
//! configuration gives by directory (ADR 0348). Only a language server asks which it is: colours,
//! motion and indentation are the same in each.
//!
//! Must not depend on: `window`, `editor` or `command`, or the file system.

use std::path::{Path, PathBuf};

/// The extensions of SQL's files. The last three name a dialect too.
pub(super) const EXTENSIONS: [&str; 6] = ["sql", "ddl", "dml", "pgsql", "psql", "mysql"];

/// A dialect of SQL that a buffer may be in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SqlDialect {
    Postgres,
    MySql,
    MariaDb,
    Sqlite,
}

impl SqlDialect {
    /// Each dialect once.
    pub const ALL: [Self; 4] = [Self::Postgres, Self::MySql, Self::MariaDb, Self::Sqlite];

    /// Its name in the configuration, in a prompt and in the modeline.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Postgres => "postgres",
            Self::MySql => "mysql",
            Self::MariaDb => "mariadb",
            Self::Sqlite => "sqlite",
        }
    }

    /// The dialect with exactly this name.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|dialect| dialect.name() == name)
    }

    /// The dialect the extension of `path` says, ignoring ASCII case; `.sql` says none.
    pub fn for_path(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?;
        let is = |known: &str| extension.eq_ignore_ascii_case(known);
        if is("pgsql") || is("psql") {
            Some(Self::Postgres)
        } else if is("mysql") {
            Some(Self::MySql)
        } else {
            None
        }
    }
}

/// The dialects the person's configuration gives (ADR 0348).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SqlDialects {
    /// `[sql] dialect`, for a file no directory below holds.
    pub default: Option<SqlDialect>,
    /// `[sql.projects]`: absolute directories, and the dialect of the files in each.
    pub projects: Vec<(PathBuf, SqlDialect)>,
}

impl SqlDialects {
    /// The dialect of the file at `path`, or of a buffer with none: its extension's, else that of
    /// the longest directory that holds it, else the default.
    pub fn of(&self, path: Option<&Path>) -> Option<SqlDialect> {
        let by_directory = |path: &Path| {
            self.projects
                .iter()
                .filter(|(directory, _)| path.starts_with(directory))
                .max_by_key(|(directory, _)| directory.components().count())
                .map(|&(_, dialect)| dialect)
        };
        path.and_then(|path| SqlDialect::for_path(path).or_else(|| by_directory(path)))
            .or(self.default)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Mode;

    #[test]
    fn sql_files_have_their_mode_and_some_a_dialect() {
        for (path, mode, dialect) in [
            ("/p/a.sql", Mode::Sql, None),
            ("/p/A.SQL", Mode::Sql, None),
            ("/p/a.ddl", Mode::Sql, None),
            ("/p/a.dml", Mode::Sql, None),
            ("/p/a.pgsql", Mode::Sql, Some(SqlDialect::Postgres)),
            ("/p/a.PSQL", Mode::Sql, Some(SqlDialect::Postgres)),
            ("/p/a.mysql", Mode::Sql, Some(SqlDialect::MySql)),
            // Databases, not text, and no extension.
            ("/p/a.sqlite", Mode::Fundamental, None),
            ("/p/a.db", Mode::Fundamental, None),
            ("/p/sql", Mode::Fundamental, None),
        ] {
            assert_eq!(Mode::for_path(Path::new(path)), mode, "{path}");
            assert_eq!(SqlDialect::for_path(Path::new(path)), dialect, "{path}");
        }
        assert_eq!(Mode::Sql.name(), "SQL");
        assert_eq!(
            Mode::Sql.default_indent(),
            crate::indent::Settings::new(4, crate::indent::Style::Spaces, 8).unwrap()
        );
        assert!(Mode::Sql.indent_rules().is_some());
    }

    #[test]
    fn a_dialect_is_known_by_its_exact_name() {
        for dialect in SqlDialect::ALL {
            assert_eq!(SqlDialect::named(dialect.name()), Some(dialect));
        }
        for name in ["", "Postgres", "postgresql", "none"] {
            assert_eq!(SqlDialect::named(name), None, "{name}");
        }
    }

    #[test]
    fn the_extension_then_the_longest_directory_then_the_default() {
        let dialects = SqlDialects {
            default: Some(SqlDialect::MariaDb),
            projects: vec![
                (PathBuf::from("/src/app/old"), SqlDialect::MySql),
                (PathBuf::from("/src/app"), SqlDialect::Sqlite),
            ],
        };
        for (path, expected) in [
            ("/src/app/a.sql", SqlDialect::Sqlite),
            ("/src/app/old/a.sql", SqlDialect::MySql),
            ("/src/app/old/a.pgsql", SqlDialect::Postgres),
            // A directory's name whole, not its start.
            ("/src/application/a.sql", SqlDialect::MariaDb),
            ("/else/a.sql", SqlDialect::MariaDb),
        ] {
            assert_eq!(dialects.of(Some(Path::new(path))), Some(expected), "{path}");
        }
        assert_eq!(dialects.of(None), Some(SqlDialect::MariaDb));
        assert_eq!(SqlDialects::default().of(Some(Path::new("/a.sql"))), None);
    }
}
