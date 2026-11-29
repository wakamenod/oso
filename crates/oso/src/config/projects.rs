//! `[projects]`: the directories `project-switch-project` looks for projects in, and how deep
//! (ADR 0197). Only the person's own configuration says this; nothing is looked at on disk
//! here.
//!
//! Must not depend on: `app` or the file system; the app expands and walks the directories.

use std::path::Path;

use toml::Spanned;
use toml::de::DeValue;

use super::paths::user_path;
use super::problems::{Found, cut, quoted};
use super::{table, type_name, unknown, whole_in};

/// The most directories `search-path` lists.
pub(super) const MAX_SEARCH_PATHS: usize = 16;
/// The longest of them, in bytes.
pub(super) const MAX_SEARCH_PATH: usize = 1024;
/// How deep below each directory projects are looked for unless `search-depth` says: a
/// project in a directory of groups, as `~/src/work/app`.
pub const DEFAULT_SEARCH_DEPTH: u8 = 2;
/// What `search-depth` takes.
const SEARCH_DEPTHS: std::ops::RangeInclusive<u8> = 1..=4;

/// `[projects]`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Projects {
    /// `search-path`: the directories looked for projects in, as written: absolute paths, or
    /// ones starting with `~/`. None unless set.
    pub search_path: Vec<String>,
    /// `search-depth`: how many levels below each directory a project may be, 1 for its
    /// children only; [`DEFAULT_SEARCH_DEPTH`] unless set.
    pub search_depth: Option<u8>,
}

impl Projects {
    /// How many levels below each directory of `search-path` a project may be.
    pub fn search_depth(&self) -> u8 {
        self.search_depth.unwrap_or(DEFAULT_SEARCH_DEPTH)
    }
}

/// `[projects]`.
pub(super) fn projects(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Projects {
    const TABLE: &str = "[projects]";
    let mut projects = Projects::default();
    let Some(entries) = table(value, TABLE, found) else {
        return projects;
    };
    for (name, value) in entries {
        match name.get_ref().as_ref() {
            "search-path" => projects.search_path = search_path(value, found),
            "search-depth" => {
                let takes = format!(
                    "[projects] search-depth takes a whole number of levels from {} to {}",
                    SEARCH_DEPTHS.start(),
                    SEARCH_DEPTHS.end()
                );
                projects.search_depth = whole_in(value, found, SEARCH_DEPTHS, &takes);
            }
            other => unknown(found, name.span().start, other, TABLE),
        }
    }
    projects
}

/// `[projects] search-path`: directories, each absolute or starting with `~/`, with no `..`,
/// and neither the home directory nor the root of the file system.
/// One that is not is said and left out; the rest are kept, each once.
fn search_path(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Vec<String> {
    const LABEL: &str = "[projects] search-path";
    let DeValue::Array(items) = value.get_ref() else {
        let what = type_name(value.get_ref());
        found.at(
            value.span().start,
            format_args!("{LABEL} takes a list of directories, such as [\"~/src\"], not {what}"),
        );
        return Vec::new();
    };
    if items.len() > MAX_SEARCH_PATHS {
        found.at(
            value.span().start,
            format_args!("{LABEL} takes at most {MAX_SEARCH_PATHS} directories"),
        );
        return Vec::new();
    }
    let mut kept: Vec<String> = Vec::with_capacity(items.len());
    for item in items {
        let Some(path) = user_path(item, LABEL, "a directory's", MAX_SEARCH_PATH, found) else {
            continue;
        };
        let up = Path::new(&path)
            .components()
            .any(|part| part == std::path::Component::ParentDir);
        // Neither is looked through whole: each holds far more than projects.
        let whole = path.trim_end_matches('/') == "~" || Path::new(&path).parent().is_none();
        if up {
            found.at(
                item.span().start,
                format_args!(
                    "{LABEL} takes paths with no `..`, not {}",
                    quoted(cut(&path))
                ),
            );
        } else if whole {
            found.at(
                item.span().start,
                format_args!(
                    "{LABEL} takes a directory below the home directory or the root, not {}",
                    quoted(cut(&path))
                ),
            );
        } else if !kept.contains(&path) {
            kept.push(path);
        }
    }
    kept
}
