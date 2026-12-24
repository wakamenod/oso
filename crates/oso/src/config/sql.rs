//! `[sql]`: the dialect of SQL files whose name says none, by default and by directory (ADR
//! 0348). Only the person's own configuration says this; nothing is looked at on disk here.
//!
//! Must not depend on: `app` or the file system; the app expands the directories.

use std::path::{Component, Path, PathBuf};

use oso_core::buffer::{SqlDialect, SqlDialects};
use toml::Spanned;
use toml::de::DeValue;

use super::paths::{expand, user_path_of};
use super::problems::{Found, cut, quoted};
use super::{table, type_name, unknown};

/// The most directories `[sql.projects]` lists.
const MAX_PROJECTS: usize = 64;
/// The longest of them, in bytes.
const MAX_PATH: usize = 1024;

/// `[sql]`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sql {
    /// `dialect`: a file's that no directory below holds.
    pub dialect: Option<SqlDialect>,
    /// `[sql.projects]`: directories, absolute or `~/…`, as written, each with its dialect.
    pub projects: Vec<(String, SqlDialect)>,
}

impl Sql {
    /// The dialects as the editor takes them, `~/` being `home`; a directory that needs a home
    /// when there is none is left out.
    pub fn dialects(&self, home: Option<&Path>) -> SqlDialects {
        let projects = self
            .projects
            .iter()
            .filter_map(|(written, dialect)| {
                expand(written, home).map(|path: PathBuf| (path, *dialect))
            })
            .collect();
        SqlDialects {
            default: self.dialect,
            projects,
        }
    }
}

/// `[sql]`.
pub(super) fn sql(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Sql {
    const TABLE: &str = "[sql]";
    let mut sql = Sql::default();
    let Some(entries) = table(value, TABLE, found) else {
        return sql;
    };
    for (name, value) in entries {
        match name.get_ref().as_ref() {
            "dialect" => sql.dialect = dialect(value, "[sql] dialect", found),
            "projects" => sql.projects = projects(value, found),
            other => unknown(found, name.span().start, other, TABLE),
        }
    }
    sql
}

/// `[sql.projects]`: each key a directory with no `..`, its value a dialect. A bad one is said
/// and left out.
fn projects(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Vec<(String, SqlDialect)> {
    const TABLE: &str = "[sql.projects]";
    let Some(entries) = table(value, TABLE, found) else {
        return Vec::new();
    };
    if entries.len() > MAX_PROJECTS {
        found.at(
            value.span().start,
            format_args!("{TABLE} takes at most {MAX_PROJECTS} directories"),
        );
        return Vec::new();
    }
    let mut kept = Vec::with_capacity(entries.len());
    for (name, value) in entries {
        let at = name.span().start;
        let Some(path) = user_path_of(name.get_ref(), at, TABLE, MAX_PATH, found) else {
            continue;
        };
        if Path::new(&path)
            .components()
            .any(|part| part == Component::ParentDir)
        {
            found.at(
                at,
                format_args!(
                    "{TABLE} takes paths with no `..`, not {}",
                    quoted(cut(&path))
                ),
            );
            continue;
        }
        if let Some(dialect) = dialect(value, TABLE, found) {
            kept.push((path, dialect));
        }
    }
    kept
}

/// A dialect's name, for `label`.
fn dialect(value: &Spanned<DeValue<'_>>, label: &str, found: &mut Found) -> Option<SqlDialect> {
    let at = value.span().start;
    let names = SqlDialect::ALL.map(SqlDialect::name).join(", ");
    let DeValue::String(name) = value.get_ref() else {
        let given = type_name(value.get_ref());
        found.at(
            at,
            format_args!("{label} takes one of {names}, not {given}"),
        );
        return None;
    };
    let dialect = SqlDialect::named(name);
    if dialect.is_none() {
        found.at(
            at,
            format_args!("{label} takes one of {names}, not {}", quoted(cut(name))),
        );
    }
    dialect
}
