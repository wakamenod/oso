//! Finding the file that a run's output names (ADR 0361), off the UI thread.
//!
//! Must not depend on: the editor or the UI thread.
//!
//! - A path that is not absolute is looked for in the run's directory, then in each one above it up
//!   to the root, as a build tool prints paths from its workspace. The first regular file counts.
//! - Nothing on another computer, an automounter's or a device's is looked at
//!   (`sessions::paths`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::app::dired::lexically_clean;
use crate::sessions::paths::resolved;

/// Where a run's places are looked for.
#[derive(Debug, Clone)]
pub(super) struct Base {
    pub(super) root: PathBuf,
    /// The directory it ran in.
    pub(super) directory: PathBuf,
}

/// What is looked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Want {
    /// The place the person chose, wherever it is.
    This,
    /// The error `count` on, or back, of those whose file is under the root.
    Error { forward: bool, count: usize },
}

impl Want {
    /// What is said when there is none.
    pub(super) fn none(self) -> &'static str {
        match self {
            Self::This => "No such file",
            Self::Error { forward: true, .. } => "No later error in a file of the project",
            Self::Error { forward: false, .. } => "No earlier error in a file of the project",
        }
    }
}

/// A file that a place names.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Found {
    /// The place's number in its run, and its path as written.
    pub(super) place: usize,
    pub(super) named: String,
    pub(super) path: PathBuf,
    /// Whether it is outside the root.
    pub(super) outside: bool,
}

/// The one of `places`, each by its number and path, that `want` asks for, or the last there is
/// before its count is reached.
pub(super) fn find(places: &[(usize, String)], base: &Base, want: Want) -> Option<Found> {
    let root = resolved(&base.root)?;
    let mut looked: HashMap<&str, Option<(PathBuf, bool)>> = HashMap::new();
    let mut last = None;
    let mut left = match want {
        Want::This => 1,
        Want::Error { count, .. } => count,
    };
    for (place, named) in places {
        let file = (looked.entry(named)).or_insert_with(|| file(named, base, &root));
        let Some((path, outside)) = file else {
            continue;
        };
        if *outside && want != Want::This {
            continue;
        }
        last = Some(Found {
            place: *place,
            named: named.clone(),
            path: path.clone(),
            outside: *outside,
        });
        left -= 1;
        if left == 0 {
            break;
        }
    }
    last
}

/// The regular file that `named` leads to, and whether it is outside `root`, the base's, links
/// followed.
fn file(named: &str, base: &Base, root: &Path) -> Option<(PathBuf, bool)> {
    let above = (base.directory.ancestors())
        .take_while(|directory| directory.starts_with(&base.root))
        .skip(1);
    std::iter::once(base.directory.as_path())
        .chain(above)
        .map(|directory| lexically_clean(Path::new(named), directory))
        .find_map(|path| {
            let real = resolved(&path)?;
            let regular = std::fs::metadata(&real).is_ok_and(|metadata| metadata.is_file());
            regular.then(|| (path, !real.starts_with(root)))
        })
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
            }
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn named(paths: &[&str]) -> Vec<(usize, String)> {
        (paths.iter().enumerate())
            .map(|(at, path)| (at, (*path).to_owned()))
            .collect()
    }

    const NEXT: Want = Want::Error {
        forward: true,
        count: 1,
    };

    #[test]
    fn a_path_is_found_from_the_run_s_directory_and_then_from_those_above() {
        let scratch = Scratch::new("above");
        let base = scratch.base("w/a");
        let found = |path: &str| Some(find(&named(&[path]), &base, NEXT)?.path);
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
}
