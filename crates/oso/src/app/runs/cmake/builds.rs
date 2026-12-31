//! The builds that CMake set up for a project (ADR 0361, step 9): where they are looked for, and which of them oso would
//! run.
//!
//! Must not depend on: the editor, threads or processes. It looks at the disk under the root, so it is
//! called off the UI thread.
//!
//! - A build is a directory with a `CMakeCache.txt`, whatever its name: directly in the project's directory, in its `build/`
//!   or in its `out/build/`. No deeper, as a build holds builds of its own for what it fetched.
//! - One in the directory of its own source is no build of the directory around it, and is not looked for.
//! - The nearest directory with any build decides, also where oso would run none of them: the tests of a project
//!   around it would say nothing of this one.
//! - A cache is a file's text: what it says is compared, but for the kind, which is shown and is only letters and digits.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::super::named::{MAX_BYTES, is_name};
use super::super::offered::{bytes_of, inside};
use super::super::python::above;
use super::BUILD;
use crate::git::printable;

/// What CMake writes into each build.
const CACHE: &str = "CMakeCache.txt";
/// The directories, in the project's, whose own directories may be builds. The empty one is the project's.
const PLACES: [&str; 3] = ["", BUILD, "out/build"];
/// The most names of a directory looked through.
const MAX_ENTRIES: usize = 10_000;
/// The most caches read for a project.
const MAX_READ: usize = 64;
/// The most of a name that is shown, and of a kind, in characters.
const MAX_SHOWN: usize = 60;
const MAX_KIND: usize = 20;

/// A build that oso would run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Build {
    /// From the project's directory, as `out/build/debug`.
    pub(super) name: String,
    /// What it is built as, as `Debug`, if its cache says it in letters and digits.
    pub(super) kind: Option<String>,
    /// When its cache was written.
    written: Option<SystemTime>,
}

/// The builds of the nearest directory above a file that has any.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Builds {
    pub(super) directory: PathBuf,
    /// The one asked for first, then `build/`, then the one that was written last.
    pub(super) good: Vec<Build>,
    /// Why the first of the others does not run.
    pub(super) bad: Option<String>,
    /// There may be more than were looked at.
    pub(super) more: bool,
}

/// The builds of the project that `file` is in, no higher than `root`, whose real path is `real`. The one that
/// `first` names of a directory, if it is one, goes before the others there.
pub(super) fn builds<'a>(
    root: &Path,
    real: &Path,
    file: &Path,
    first: impl Fn(&Path) -> Option<&'a str>,
) -> Option<Builds> {
    above(root, file).find_map(|directory| builds_in(directory, real, first(directory)))
}

/// The builds of the project in `directory`, or `None` if it has none, good or bad.
fn builds_in(directory: &Path, real: &Path, first: Option<&str>) -> Option<Builds> {
    let of = inside(directory, real)?;
    let (names, mut more) = names(directory, first);
    let (mut good, mut bad) = (Vec::new(), None);
    let (mut seen, mut read) = (HashSet::new(), 0);
    for name in names {
        let path = directory.join(&name);
        let Some(at) = inside(&path, real).filter(|_| inside(&path.join(CACHE), real).is_some())
        else {
            continue;
        };
        // A link to one of the others.
        if !seen.insert(at.clone()) {
            continue;
        }
        if read == MAX_READ {
            more = true;
            break;
        }
        read += 1;
        match looked(&path, &name, (&of, &at, real)) {
            Looked::Good(build) => good.push(build),
            Looked::Bad(why) => bad = bad.or(Some(why)),
            Looked::Own => {}
        }
    }
    good.sort_by_key(|build| {
        let other = (Some(build.name.as_str()) != first, build.name != BUILD);
        (other, std::cmp::Reverse(build.written))
    });
    let any = !good.is_empty() || bad.is_some();
    any.then(|| Builds {
        directory: directory.to_path_buf(),
        good,
        bad,
        more,
    })
}

/// The names in `directory` that may be builds, `first`, then `build`, then the others in their order, and whether
/// there may be more. Of a place with too many only `build` is taken, and `first` in any case.
fn names(directory: &Path, first: Option<&str>) -> (Vec<PathBuf>, bool) {
    let (mut names, mut more) = (Vec::new(), false);
    for place in PLACES {
        let Ok(entries) = std::fs::read_dir(directory.join(place)) else {
            continue;
        };
        let mut found: Vec<PathBuf> = (entries.take(MAX_ENTRIES + 1))
            .filter_map(|entry| Some(Path::new(place).join(entry.ok()?.file_name())))
            .collect();
        if found.len() > MAX_ENTRIES {
            more = true;
            found = vec![Path::new(place).join(BUILD)];
        }
        // Cheap, before any link is followed.
        found.retain(|name| directory.join(name).join(CACHE).symlink_metadata().is_ok());
        names.append(&mut found);
    }
    let first = first.map(PathBuf::from);
    names.extend(first.clone().filter(|name| {
        let there = directory.join(name).join(CACHE).symlink_metadata();
        there.is_ok() && !names.contains(name)
    }));
    names.sort_by_key(|name| {
        let other = (Some(name) != first.as_ref(), name != Path::new(BUILD));
        (other, name.clone())
    });
    (names, more)
}

/// What a directory with a cache is.
enum Looked {
    Good(Build),
    /// Why it does not run.
    Bad(String),
    /// It is built where its source is: a project of its own.
    Own,
}

/// What the build `name` at `path` is, whose real path is `at`, for the project whose real path is `of`.
fn looked(path: &Path, name: &Path, (of, at, real): (&Path, &Path, &Path)) -> Looked {
    let shown = printable(&name.to_string_lossy(), MAX_SHOWN);
    let Some(bytes) = bytes_of(&path.join(CACHE), real) else {
        return Looked::Bad(format!("{shown}/{CACHE} cannot be read"));
    };
    if bytes.len() > MAX_BYTES {
        return Looked::Bad(format!("{shown}/{CACHE} is too large to read"));
    }
    let text = String::from_utf8_lossy(&bytes);
    let directory = |name: &str| Path::new(entry(&text, name)?).canonicalize().ok();
    let source = directory("CMAKE_HOME_DIRECTORY");
    if source.as_deref() == Some(at) {
        return Looked::Own;
    }
    let again = format!("remove it, and cmake -B {shown} makes it again");
    if !source.is_some_and(|source| source.starts_with(of)) {
        return Looked::Bad(format!(
            "{shown}/ was not set up for this directory; {again}"
        ));
    }
    // A copy has the right source. CMake says an error for it, but builds all the same and ends with 0. Each cache
    // says its place, as the path that CMake was given, with its links.
    if entry(&text, "CMAKE_CACHEFILE_DIR").is_none() {
        return Looked::Bad(format!(
            "{shown}/ does not say where it was set up; {again}"
        ));
    }
    if directory("CMAKE_CACHEFILE_DIR").as_deref() != Some(at) {
        return Looked::Bad(format!("{shown}/ was set up in another place; {again}"));
    }
    let several = ["Multi-Config", "Xcode", "Visual Studio"];
    let generator = entry(&text, "CMAKE_GENERATOR");
    if generator.is_none_or(|of| several.iter().any(|kind| of.contains(kind))) {
        return Looked::Bad(format!(
            "{shown}/ has several configurations, and oso does not know which; C-c c c runs a command"
        ));
    }
    let Some(name) = name.to_str().filter(|name| is_name(name)) else {
        return Looked::Bad(format!(
            "the name {shown} has signs that oso gives to no program; C-c c c runs a command"
        ));
    };
    let is_kind = |kind: &&str| {
        let plain = kind.chars().all(|c| c.is_ascii_alphanumeric());
        !kind.is_empty() && kind.len() <= MAX_KIND && plain
    };
    Looked::Good(Build {
        name: name.to_owned(),
        kind: (entry(&text, "CMAKE_BUILD_TYPE").filter(is_kind)).map(str::to_owned),
        written: (std::fs::metadata(path.join(CACHE)).ok()).and_then(|of| of.modified().ok()),
    })
}

/// The value of `name` in the cache `text`.
fn entry<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    text.lines().find_map(|line| {
        let (_, value) = line
            .strip_prefix(name)?
            .strip_prefix(':')?
            .split_once('=')?;
        Some(value.trim_end())
    })
}

#[cfg(all(test, unix))]
mod tests;
