//! Finding the file that a run's output names (ADR 0361), off the UI thread.
//!
//! Must not depend on: the editor or the UI thread.
//!
//! - A path that is not absolute is looked for in the directory its tool said it was in, if any,
//!   then in the run's, then in each one above it up to the root, as a build tool prints paths
//!   from its workspace. The first regular file counts.
//! - A name with no directory that is in none of those, as Go, Swift, Java and a C compiler below
//!   `make` write it, is looked for among the project's files, as `project-find-file` lists them
//!   (ADR 0114), but no link, and within its limits. Where the output tells its directory, as a call of Java's does
//!   by the package, only those there count ([`of_directory`]). The one the person picked for it before is
//!   taken. Several are never guessed among: all are given, the nearest to the root first.
//! - The project is walked once a look at most, never a root that is or holds the home directory,
//!   and a newer look stops it.
//! - Of the calls of one failure, the first whose file is under the root counts, in the order
//!   given.
//! - Nothing on another computer, an automounter's or a device's is looked at
//!   (`sessions::paths`).

use std::cell::Cell;
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use crate::app::dired::lexically_clean;
use crate::sessions::paths::resolved;
use crate::walk::{self, File, Limits, Visit};

/// The most files of one name that are given.
const MAX_ALIKE: usize = 64;

/// Where a run's places are looked for.
#[derive(Debug, Clone)]
pub(super) struct Base {
    pub(super) root: PathBuf,
    /// The directory it ran in.
    pub(super) directory: PathBuf,
    pub(super) home: Option<PathBuf>,
    /// The files the person picked for names with no directory.
    pub(super) picked: HashMap<String, PathBuf>,
}

/// A place to look for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Named {
    /// Its number in its run.
    pub(super) place: usize,
    /// Its path, as written, and the directory its tool said it was in.
    pub(super) path: String,
    pub(super) directory: Option<Arc<str>>,
}

/// What is looked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Want {
    /// The place the person chose, wherever it is.
    This,
    /// That place too, with no regard to the file picked for its name before.
    Again,
    /// The place of the test that the cursor went to, which nobody asked to open: under the root.
    Follow,
    /// The error `count` on, or back, of those whose file is under the root.
    Error { forward: bool, count: usize },
}

impl Want {
    /// Whether a file outside the root counts.
    fn anywhere(self) -> bool {
        matches!(self, Self::This | Self::Again)
    }

    /// What is said when there is none.
    pub(super) fn none(self) -> &'static str {
        match self {
            Self::This | Self::Again | Self::Follow => "No such file",
            Self::Error { forward: true, .. } => "No later error in a file of the project",
            Self::Error { forward: false, .. } => "No earlier error in a file of the project",
        }
    }
}

/// A file that a place names, or several that it may.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Found {
    /// The place's number in its run, and its path as written.
    pub(super) place: usize,
    pub(super) named: String,
    /// One, or several to choose from.
    pub(super) paths: Vec<PathBuf>,
    /// Whether it is outside the root.
    pub(super) outside: bool,
}

/// The files that a path as written may mean, and whether they are outside the root.
type Files = (Vec<PathBuf>, bool);

/// The one of `failures` that `want` asks for, each the places it may be gone to at, the best
/// first, or the last there is before its count is reached. `stopped` ends the walk.
pub(super) fn find(
    failures: &[Vec<Named>],
    base: &Base,
    want: Want,
    stopped: &dyn Fn() -> bool,
) -> Option<Found> {
    let mut last = None;
    let mut left = match want {
        Want::This | Want::Again | Want::Follow => 1,
        Want::Error { count, .. } => count,
    };
    each(failures, base, want.anywhere(), stopped, |_, found| {
        last = Some(found);
        left -= 1;
        left > 0
    });
    last
}

/// Gives `take` the files of each of `failures` that has one, with its number among them, until
/// it says no more: those under the root alone, unless `anywhere`. `stopped` ends the look.
pub(super) fn each(
    failures: &[Vec<Named>],
    base: &Base,
    anywhere: bool,
    stopped: &dyn Fn() -> bool,
    mut take: impl FnMut(usize, Found) -> bool,
) {
    let Some(root) = resolved(&base.root) else {
        return;
    };
    let mut looked: HashMap<(&str, Option<&str>), Option<Files>> = HashMap::new();
    let mut alike = None;
    for (number, failure) in failures.iter().enumerate() {
        if stopped() {
            return;
        }
        let found = failure.iter().find_map(|named| {
            let key = (named.path.as_str(), named.directory.as_deref());
            let files = (looked.entry(key))
                .or_insert_with(|| {
                    file(named, base, &root)
                        .map(|(path, outside)| (vec![path], outside))
                        .or_else(|| {
                            let name = bare(&named.path)?;
                            if let Some(picked) = base.picked.get(name)
                                && let Some((path, false)) = regular(picked.clone(), &root)
                                && !of_directory(std::slice::from_ref(&path), named).is_empty()
                            {
                                return Some((vec![path], false));
                            }
                            let alike =
                                alike.get_or_insert_with(|| walked(failures, base, &root, stopped));
                            let files = of_directory(alike.get(name)?, named);
                            (!files.is_empty()).then_some((files, false))
                        })
                })
                .as_ref()?;
            (anywhere || !files.1).then(|| Found {
                place: named.place,
                named: named.path.clone(),
                paths: files.0.clone(),
                outside: files.1,
            })
        });
        if let Some(found) = found
            && !take(number, found)
        {
            return;
        }
    }
}

/// The regular file that `named` leads to by the directories, and whether it is outside `root`,
/// the base's, links followed.
fn file(named: &Named, base: &Base, root: &Path) -> Option<(PathBuf, bool)> {
    let said = (named.directory.as_deref())
        .map(|directory| lexically_clean(Path::new(directory), &base.directory));
    let above = (base.directory.ancestors())
        .take_while(|directory| directory.starts_with(&base.root))
        .skip(1);
    (said.as_deref().into_iter())
        .chain(std::iter::once(base.directory.as_path()))
        .chain(above)
        .map(|directory| lexically_clean(Path::new(&named.path), directory))
        .find_map(|path| regular(path, root))
}

/// `path`, if a regular file is there, and whether it is outside `root`, links followed.
fn regular(path: PathBuf, root: &Path) -> Option<(PathBuf, bool)> {
    let real = resolved(&path)?;
    let regular = std::fs::metadata(&real).is_ok_and(|metadata| metadata.is_file());
    regular.then(|| (path, !real.starts_with(root)))
}

/// The file name that `path` is, if it names no directory but `.`.
pub(super) fn bare(path: &str) -> Option<&str> {
    let mut parts = (Path::new(path).components()).filter(|part| *part != Component::CurDir);
    match (parts.next(), parts.next()) {
        (Some(Component::Normal(name)), None) => name.to_str(),
        _ => None,
    }
}

/// Those of `files`, which have the name of `named`, that are in the directory it tells, as a call of Java's tells
/// one by its class's package. A file of Java's is in no other. In other languages, as Kotlin may leave the first
/// parts of a package out of the path, those count that are in as much of its end as any is, or else all.
fn of_directory(files: &[PathBuf], named: &Named) -> Vec<PathBuf> {
    let told = named.directory.as_deref().map(Path::new);
    let Some(mut directory) = told.filter(|directory| directory.is_relative()) else {
        return files.to_vec();
    };
    let strict = named.path.ends_with(".java");
    loop {
        let within = |file: &&PathBuf| (file.parent()).is_some_and(|of| of.ends_with(directory));
        let found: Vec<PathBuf> = files.iter().filter(within).cloned().collect();
        let mut parts = directory.components();
        if !found.is_empty() || strict || parts.next().is_none() {
            return found;
        }
        directory = parts.as_path();
    }
}

/// The project's files that have a name which one of `failures` gives with no directory, by that
/// name.
fn walked(
    failures: &[Vec<Named>],
    base: &Base,
    root: &Path,
    stopped: &dyn Fn() -> bool,
) -> HashMap<String, Vec<PathBuf>> {
    struct Alike<'a> {
        root: &'a Path,
        found: HashMap<String, Vec<PathBuf>>,
        /// How many names have as many files as are given.
        full: &'a Cell<usize>,
    }
    impl Visit for Alike<'_> {
        fn file(&mut self, file: File<'_>) {
            let path = Path::new(&*file.path);
            // A link that leaves the root is listed unlooked at; none is given.
            if file.link {
                return;
            }
            let name = path.file_name().and_then(|name| name.to_str());
            if let Some(files) = name.and_then(|name| self.found.get_mut(name))
                && files.len() < MAX_ALIKE
            {
                files.push(self.root.join(path));
                if files.len() == MAX_ALIKE {
                    self.full.set(self.full.get() + 1);
                }
            }
        }
    }
    let names = (failures.iter().flatten()).filter_map(|named| bare(&named.path));
    let full = Cell::new(0);
    let mut alike = Alike {
        root: &base.root,
        found: names.map(|name| (name.to_owned(), Vec::new())).collect(),
        full: &full,
    };
    let wanted = alike.found.len();
    let home = walk::real_home(base.home.as_deref());
    if !walk::holds_home(&base.root, home.as_deref()) {
        let stop = || stopped() || full.get() == wanted;
        let _ = walk::walk_files(
            &base.root,
            home.as_deref(),
            Limits::PROJECT,
            &stop,
            &mut alike,
        );
    }
    let mut found = alike.found;
    for files in found.values_mut() {
        files.retain(|path| matches!(regular(path.clone(), root), Some((_, false))));
        files.sort_by_cached_key(|path| (path.components().count(), path.clone()));
    }
    found.retain(|_, files| !files.is_empty());
    found
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// A directory of its own, gone at the end.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let base = std::env::temp_dir().canonicalize().unwrap();
            let root = base.join(format!("oso-run-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            for file in ["w/a/src/lib.rs", "w/a/x.c", "w/x.c", "other/o.rs"] {
                let file = root.join(file);
                std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                std::fs::write(file, "text\n").unwrap();
            }
            std::os::unix::fs::symlink(root.join("other/o.rs"), root.join("w/link.rs")).unwrap();
            Self(root)
        }

        fn base(&self, directory: &str) -> Base {
            Base {
                root: self.0.join("w"),
                directory: self.0.join(directory),
                home: None,
                picked: HashMap::new(),
            }
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn one(place: usize, path: &str, directory: Option<&str>) -> Named {
        Named {
            place,
            path: path.to_owned(),
            directory: directory.map(Into::into),
        }
    }

    /// Each a failure of its own.
    fn named(paths: &[&str]) -> Vec<Vec<Named>> {
        (paths.iter().enumerate())
            .map(|(at, path)| vec![one(at, path, None)])
            .collect()
    }

    fn find(failures: &[Vec<Named>], base: &Base, want: Want) -> Option<Found> {
        super::find(failures, base, want, &|| false)
    }

    const NEXT: Want = Want::Error {
        forward: true,
        count: 1,
    };

    #[test]
    fn a_path_is_found_from_the_run_s_directory_and_then_from_those_above() {
        let scratch = Scratch::new("above");
        let base = scratch.base("w/a");
        let found = |path: &str| find(&named(&[path]), &base, NEXT)?.paths.pop();
        assert_eq!(found("x.c"), Some(scratch.0.join("w/a/x.c")));
        assert_eq!(
            found("a/src/lib.rs"),
            Some(scratch.0.join("w/a/src/lib.rs"))
        );
        assert_eq!(found("../x.c"), Some(scratch.0.join("w/x.c")));
        assert_eq!(found("w/x.c"), None, "not from above the root");
    }

    #[test]
    fn an_error_s_file_is_under_the_root_and_a_chosen_one_may_be_elsewhere() {
        let scratch = Scratch::new("outside");
        let base = scratch.base("w");
        let outside = scratch.0.join("other/o.rs");
        let outside = outside.to_str().unwrap();
        for path in [outside, "../other/o.rs", "link.rs", "a", "gone.rs"] {
            assert_eq!(find(&named(&[path]), &base, NEXT), None, "{path}");
        }
        for path in [outside, "../other/o.rs", "link.rs"] {
            let found = find(&named(&[path]), &base, Want::This).unwrap();
            assert!(found.outside, "{path}");
        }
        assert_eq!(find(&named(&["a"]), &base, Want::This), None, "a directory");
        assert!(!find(&named(&["x.c"]), &base, Want::This).unwrap().outside);
    }

    #[test]
    fn errors_with_no_file_are_passed_over_and_a_count_stops_at_the_last() {
        let scratch = Scratch::new("count");
        let base = scratch.base("w");
        let places = named(&["/gone.rs", "x.c", "std/panicking.rs", "a/x.c"]);
        let went = |count| {
            let want = Want::Error {
                forward: true,
                count,
            };
            find(&places, &base, want).map(|found| found.place)
        };
        assert_eq!(went(1), Some(1));
        assert_eq!(went(2), Some(3));
        assert_eq!(went(9), Some(3));
    }

    #[test]
    fn a_path_is_looked_for_first_where_its_tool_said_it_was() {
        let scratch = Scratch::new("said");
        let base = scratch.base("w");
        let found = |directory: Option<&str>| {
            let failure = [vec![one(0, "x.c", directory)]];
            find(&failure, &base, NEXT)?.paths.pop()
        };
        assert_eq!(found(None), Some(scratch.0.join("w/x.c")));
        assert_eq!(found(Some("a")), Some(scratch.0.join("w/a/x.c")));
        let whole = scratch.0.join("w/a");
        assert_eq!(found(whole.to_str()), Some(scratch.0.join("w/a/x.c")));
        assert_eq!(found(Some("gone")), Some(scratch.0.join("w/x.c")));
    }

    /// Java's files are in the directory of their package; Kotlin leaves out what all packages share.
    #[test]
    fn a_name_whose_directory_is_told_is_looked_for_there() {
        let scratch = Scratch::new("told");
        for file in [
            "w/src/java/p/a/T.java",
            "w/src/java/p/b/T.java",
            "w/src/kotlin/a/K.kt",
            "w/src/kotlin/b/K.kt",
            "w/src/kotlin/L.kt",
        ] {
            let file = scratch.0.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, "text\n").unwrap();
        }
        let mut base = scratch.base("w");
        let found = |path: &str, directory: &str, base: &Base| {
            let failure = [vec![one(0, path, Some(directory))]];
            Some(find(&failure, base, NEXT)?.paths)
        };
        let all = |files: &[&str]| Some(files.iter().map(|file| scratch.0.join(file)).collect());
        assert_eq!(
            found("T.java", "p/b", &base),
            all(&["w/src/java/p/b/T.java"])
        );
        assert_eq!(found("T.java", "org/junit", &base), None, "another's");
        assert_eq!(
            found("K.kt", "com/shop/b", &base),
            all(&["w/src/kotlin/b/K.kt"])
        );
        let both = all(&["w/src/kotlin/a/K.kt", "w/src/kotlin/b/K.kt"]);
        assert_eq!(found("K.kt", "com/shop", &base), both);
        assert_eq!(
            found("L.kt", "com/shop", &base),
            all(&["w/src/kotlin/L.kt"])
        );
        // One picked for the name counts only where it is in that directory.
        (base.picked).insert("T.java".to_owned(), scratch.0.join("w/src/java/p/a/T.java"));
        assert_eq!(
            found("T.java", "p/b", &base),
            all(&["w/src/java/p/b/T.java"])
        );
        assert_eq!(
            found("T.java", "p/a", &base),
            all(&["w/src/java/p/a/T.java"])
        );
    }

    #[test]
    fn a_bare_name_is_looked_for_in_the_project_and_several_are_all_given() {
        let scratch = Scratch::new("bare");
        for file in [
            "w/b/deep/T.java",
            "w/b/U.java",
            "w/c/U.java",
            "other/V.java",
        ] {
            let file = scratch.0.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, "text\n").unwrap();
        }
        std::os::unix::fs::symlink(scratch.0.join("other/V.java"), scratch.0.join("w/V.java"))
            .unwrap();
        let mut base = scratch.base("w/a");
        let found = |path: &str, base: &Base| Some(find(&named(&[path]), base, NEXT)?.paths);
        let all = |files: &[&str]| Some(files.iter().map(|file| scratch.0.join(file)).collect());
        assert_eq!(found("T.java", &base), all(&["w/b/deep/T.java"]));
        assert_eq!(found("./T.java", &base), all(&["w/b/deep/T.java"]));
        assert_eq!(found("U.java", &base), all(&["w/b/U.java", "w/c/U.java"]));
        assert_eq!(found("V.java", &base), None, "a link out of the root");
        assert_eq!(found("deep/T.java", &base), None, "no bare name");
        // What was picked is taken while it is there and in the project.
        for (picked, expected) in [
            ("w/c/U.java", all(&["w/c/U.java"])),
            ("other/o.rs", all(&["w/b/U.java", "w/c/U.java"])),
            ("w/gone/U.java", all(&["w/b/U.java", "w/c/U.java"])),
        ] {
            (base.picked).insert("U.java".to_owned(), scratch.0.join(picked));
            assert_eq!(found("U.java", &base), expected, "{picked}");
        }
        // Not in a root that is the home directory, and not once a newer look began.
        base.home = Some(base.root.clone());
        assert_eq!(found("T.java", &base), None);
        base.home = None;
        let failure = named(&["T.java"]);
        assert_eq!(super::find(&failure, &base, NEXT, &|| true), None);
    }

    #[test]
    fn a_failure_is_gone_to_once_at_the_first_of_its_calls_in_the_project() {
        let scratch = Scratch::new("calls");
        let base = scratch.base("w");
        let calls = |from: usize, paths: &[&str]| -> Vec<Named> {
            (paths.iter().enumerate())
                .map(|(at, path)| one(from + at, path, None))
                .collect()
        };
        let failures = [
            calls(0, &["/usr/lib/unittest.py", "a/x.c", "x.c"]),
            calls(3, &["/gone.py", "node.js"]),
            calls(5, &["x.c"]),
        ];
        let went = |count| {
            let want = Want::Error {
                forward: true,
                count,
            };
            find(&failures, &base, want).map(|found| found.place)
        };
        assert_eq!(went(1), Some(1));
        assert_eq!(went(2), Some(5), "past the one with none in the project");
    }
}
