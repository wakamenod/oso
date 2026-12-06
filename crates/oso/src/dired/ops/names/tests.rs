//! Tests of what `C-c C-c` does to a listing's files, on scratch directories.
//!
//! Must not depend on: `app` or winit.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use super::super::{Kind, Outcome, Plan, Progress, run};
use super::{Change, parts};

struct Scratch(PathBuf);

impl Scratch {
    fn new(test: &str) -> Self {
        let path = std::env::temp_dir().join(format!("osonames-{}-{test}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn file(&self, name: &str, text: &str) {
        let path = self.0.join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, text).unwrap();
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.0.join(name)).unwrap_or_default()
    }

    /// The entries of the directory, sorted.
    fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = (fs::read_dir(&self.0).unwrap())
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A plan of the rows `changes` names, each as it is now: `(name, new name, new target)`.
fn plan(directory: &Path, changes: &[(&str, Option<&str>, Option<&str>)]) -> Plan {
    let identity = oso_platform::file_meta::Directory::open(directory)
        .and_then(|listed| listed.identity())
        .unwrap();
    Plan {
        kind: Kind::Names,
        directory: directory.to_path_buf(),
        identity,
        names: (changes.iter())
            .map(|(name, ..)| OsString::from(name))
            .collect(),
        directories: (changes.iter())
            .map(|(name, ..)| {
                fs::symlink_metadata(directory.join(name)).is_ok_and(|meta| meta.is_dir())
            })
            .collect(),
        target: PathBuf::new(),
        overwrite: None,
        changes: (changes.iter())
            .map(|(_, to, link)| Change {
                to: to.map(PathBuf::from),
                link: link.map(PathBuf::from),
            })
            .collect(),
    }
}

fn ran(plan: &Plan) -> Outcome {
    let mut each = |_| {};
    run(
        plan,
        &mut Progress {
            stop: &|| false,
            each: &mut each,
        },
    )
}

#[test]
fn a_new_name_is_plain_parts_below_the_directory() {
    assert_eq!(parts(Path::new("b.txt")), Some(vec!["b.txt".into()]));
    assert_eq!(
        parts(Path::new("new/deep/b.txt")),
        Some(vec!["new".into(), "deep".into(), "b.txt".into()])
    );
    for refused in [
        "", "/tmp/b", "../b", "a/../b", "a//b", "a/", "./b", "a/./b", ".",
    ] {
        assert_eq!(parts(Path::new(refused)), None, "{refused}");
    }
}

#[test]
fn a_swap_and_a_cycle_go_through_a_temporary_name() {
    let scratch = Scratch::new("cycle");
    for name in ["a", "b", "c", "x", "y"] {
        scratch.file(name, name);
    }
    let outcome = ran(&plan(
        &scratch.0,
        &[
            ("a", Some("b"), None),
            ("b", Some("c"), None),
            ("c", Some("a"), None),
            ("x", Some("y"), None),
            ("y", Some("x"), None),
        ],
    ));
    assert_eq!(outcome.error, None);
    assert!(outcome.existing.is_empty(), "no name is written over");
    assert_eq!(
        [scratch.read("a"), scratch.read("b"), scratch.read("c")],
        ["c", "a", "b"]
    );
    assert_eq!([scratch.read("x"), scratch.read("y")], ["y", "x"]);
    assert_eq!(
        scratch.names(),
        ["a", "b", "c", "x", "y"],
        "nothing left aside"
    );
    assert_eq!(outcome.done, 5);
    assert_eq!(outcome.moved.len(), 5);
}

#[test]
fn a_chain_goes_in_order_and_directories_on_the_way_are_made() {
    let scratch = Scratch::new("chain");
    scratch.file("a", "a");
    scratch.file("b", "b");
    scratch.file("sub/kept", "");
    let outcome = ran(&plan(
        &scratch.0,
        &[("a", Some("b"), None), ("b", Some("sub/new/b"), None)],
    ));
    assert_eq!(outcome.error, None);
    assert_eq!(scratch.read("b"), "a");
    assert_eq!(scratch.read("sub/new/b"), "b");
    assert!(outcome.touched.contains(&scratch.0.join("sub/new")));
}

#[test]
fn what_is_at_a_new_name_is_asked_about_and_written_over_only_when_said() {
    let scratch = Scratch::new("existing");
    scratch.file("a", "a");
    scratch.file("b", "b");
    scratch.file("c", "old");
    scratch.file("sub/d", "old");
    let mut asked = plan(
        &scratch.0,
        &[("a", Some("c"), None), ("b", Some("sub/d"), None)],
    );
    let outcome = ran(&asked);
    let paths: Vec<PathBuf> = outcome.existing.iter().map(|e| e.path.clone()).collect();
    assert_eq!(paths, [scratch.0.join("c"), scratch.0.join("sub/d")]);
    assert_eq!(outcome.done, 0, "nothing before the questions");
    // Yes to `c`; no to `sub/d`, whose rename the host then leaves out.
    asked.overwrite = Some(vec![scratch.0.join("c")]);
    asked.names.pop();
    asked.directories.pop();
    asked.changes.pop();
    let outcome = ran(&asked);
    assert_eq!(outcome.error, None);
    assert_eq!(scratch.read("c"), "a");
    assert_eq!(scratch.read("sub/d"), "old");
    assert_eq!(scratch.read("b"), "b");
}

#[test]
fn a_directory_is_never_written_over_nor_put_inside_itself() {
    let scratch = Scratch::new("directories");
    scratch.file("dir/inside", "");
    scratch.file("other/inside", "");
    scratch.file("file", "");
    for change in [
        ("dir", Some("other"), None),
        ("file", Some("other"), None),
        ("dir", Some("dir/deeper"), None),
        ("file", Some("file/x"), None),
    ] {
        let outcome = ran(&plan(&scratch.0, &[change]));
        assert!(outcome.error.is_some(), "{change:?}");
        assert_eq!(outcome.done, 0);
    }
    assert_eq!(scratch.names(), ["dir", "file", "other"]);
}

#[test]
fn a_row_listed_as_one_kind_and_now_another_stops_it_before_anything() {
    let scratch = Scratch::new("kind");
    scratch.file("a", "");
    let mut planned = plan(&scratch.0, &[("a", Some("b"), None)]);
    planned.directories = vec![true];
    let outcome = ran(&planned);
    assert!(
        outcome
            .error
            .unwrap()
            .contains("changed since it was listed")
    );
    assert_eq!(scratch.names(), ["a"]);
}

#[cfg(unix)]
#[test]
fn a_link_is_pointed_again_with_the_words_typed_then_renamed() {
    use std::os::unix::fs::symlink;
    let scratch = Scratch::new("links");
    scratch.file("a.txt", "a");
    for name in ["rel", "abs", "empty", "renamed"] {
        symlink("a.txt", scratch.0.join(name)).unwrap();
    }
    let outcome = ran(&plan(
        &scratch.0,
        &[
            ("rel", None, Some("sub/b.txt")),
            ("abs", None, Some("/somewhere/else")),
            // What an emptied target becomes, as in Emacs.
            ("empty", None, Some("/dev/null")),
            ("renamed", Some("lnk"), Some("b.txt")),
        ],
    ));
    assert_eq!(outcome.error, None);
    let link = |name: &str| fs::read_link(scratch.0.join(name)).unwrap();
    assert_eq!(
        link("rel"),
        PathBuf::from("sub/b.txt"),
        "relative, and dangling"
    );
    assert_eq!(link("abs"), PathBuf::from("/somewhere/else"));
    assert_eq!(link("empty"), PathBuf::from("/dev/null"));
    assert_eq!(link("lnk"), PathBuf::from("b.txt"));
    assert!(!scratch.0.join("renamed").exists());
    assert_eq!(
        scratch.read("a.txt"),
        "a",
        "what a link led to is untouched"
    );
    // A link renamed is not a file that moved.
    assert!(outcome.moved.is_empty());
}

#[cfg(unix)]
#[test]
fn a_row_pointed_again_must_still_be_a_link_and_a_path_through_a_link_is_refused() {
    use std::os::unix::fs::symlink;
    let scratch = Scratch::new("no-link");
    scratch.file("a", "");
    scratch.file("real/x", "");
    symlink("real", scratch.0.join("via")).unwrap();
    let outcome = ran(&plan(&scratch.0, &[("a", None, Some("b"))]));
    assert!(outcome.error.unwrap().contains("is no link"));
    let outcome = ran(&plan(&scratch.0, &[("a", Some("via/a"), None)]));
    assert!(outcome.error.unwrap().contains("is no directory"));
    assert!(scratch.0.join("a").exists());
    assert!(!scratch.0.join("real/a").exists());
}
