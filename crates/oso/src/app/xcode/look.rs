//! Which Xcode project is near a file, and the schemes it has files for (ADR 0346, step 6), told
//! by names alone; and which names go on a command line.
//!
//! Must not depend on: the UI thread or the editor; this reads names of directories, no contents,
//! and runs nothing.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::git::printable;

/// The most names read of a directory.
const MAX_NAMES: usize = 10_000;
/// The most projects of a directory, and the most people's schemes of one, looked into.
const MAX_LOOKED: usize = 100;
/// The most characters said of a name.
pub(super) const MAX_SAID: usize = 100;

/// A directory with Xcode projects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) struct Found {
    pub(in crate::app) dir: PathBuf,
    /// Its workspaces, or with none its projects, by name.
    pub(in crate::app) projects: Vec<Project>,
}

/// An `.xcworkspace` or an `.xcodeproj`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) struct Project {
    /// Its directory's name, with the extension.
    pub(in crate::app) name: String,
    pub(in crate::app) workspace: bool,
    /// The names of the scheme files in it, and for a workspace of those in the projects beside
    /// it.
    pub(in crate::app) schemes: Vec<String>,
}

/// The nearest directory with an Xcode project, from `from` up to `root`.
///
/// # Errors
///
/// That there is none, for a person.
pub(in crate::app) fn look(from: &Path, root: &Path) -> Result<Found, String> {
    let from = if from.starts_with(root) { from } else { root };
    (from.ancestors())
        .take_while(|dir| dir.starts_with(root))
        // A project holds a workspace of its own, which is not the one to bind.
        .filter(|dir| !is_bundle(dir))
        .find_map(projects)
        .ok_or_else(|| {
            "No .xcworkspace or .xcodeproj here or above, up to the project's root".to_owned()
        })
}

/// Whether `dir` is a project or a workspace itself.
fn is_bundle(dir: &Path) -> bool {
    dir.extension()
        .is_some_and(|extension| extension == "xcodeproj" || extension == "xcworkspace")
}

/// The projects in `dir`, if it has any.
fn projects(dir: &Path) -> Option<Found> {
    let workspaces = directories(dir, "xcworkspace");
    let alone = directories(dir, "xcodeproj");
    let workspace = !workspaces.is_empty();
    let beside: BTreeSet<String> = if workspace {
        (alone.iter())
            .flat_map(|name| schemes(&dir.join(name)))
            .collect()
    } else {
        BTreeSet::new()
    };
    let names = if workspace { workspaces } else { alone };
    let projects: Vec<Project> = (names.into_iter())
        .map(|name| {
            let mut all = beside.clone();
            all.extend(schemes(&dir.join(&name)));
            Project {
                name,
                workspace,
                schemes: all.into_iter().collect(),
            }
        })
        .collect();
    (!projects.is_empty()).then(|| Found {
        dir: dir.to_owned(),
        projects,
    })
}

/// The names of the scheme files in `project`: the shared ones, and each person's.
fn schemes(project: &Path) -> BTreeSet<String> {
    let people = project.join("xcuserdata");
    let mut found = scheme_files(&project.join("xcshareddata"));
    for person in directories(&people, "xcuserdatad") {
        found.extend(scheme_files(&people.join(person)));
    }
    found
}

fn scheme_files(data: &Path) -> BTreeSet<String> {
    names(&data.join("xcschemes"), "xcscheme", false)
        .filter_map(|name| Some(name.strip_suffix(".xcscheme")?.to_owned()))
        .collect()
}

/// The directories in `dir` with `extension`, in order. A link is none.
fn directories(dir: &Path, extension: &str) -> Vec<String> {
    let mut found: Vec<String> = names(dir, extension, true).collect();
    found.sort_unstable();
    found.truncate(MAX_LOOKED);
    found
}

/// The names in `dir` with `extension`, of its directories or of what else is there.
fn names<'a>(
    dir: &Path,
    extension: &'a str,
    directories: bool,
) -> impl Iterator<Item = String> + 'a {
    (fs::read_dir(dir).into_iter().flatten())
        .take(MAX_NAMES)
        .flatten()
        .filter(move |entry| {
            (entry.file_type()).is_ok_and(|kind| kind.is_dir() == directories)
                && (Path::new(&entry.file_name()).extension()).is_some_and(|it| it == extension)
        })
        .filter_map(|entry| entry.file_name().into_string().ok())
}

/// Refuses a name that would not go as it is: release 1.3.0 of `xcode-build-server` puts the names
/// it is given in a shell's command, between single quotes, and one that starts with a `-` would
/// be read as an option.
///
/// # Errors
///
/// Why, for a person.
pub(super) fn check(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("No scheme was named".to_owned());
    }
    let why = if name.contains('\'') {
        "holds a '"
    } else if name.contains(char::is_control) {
        "holds a control character"
    } else if name.starts_with('-') {
        "starts with a -"
    } else {
        return Ok(());
    };
    Err(format!(
        "{} {why}, so oso does not give it to xcode-build-server",
        printable(name, MAX_SAID)
    ))
}

#[cfg(test)]
mod tests;
