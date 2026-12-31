//! dune's root, on directories made for each test.
//!
//! Must not depend on: dune, the editor or a server; these look at files only.

use std::env;

use super::*;

/// A fresh directory for one test, with an empty file at each of `files`.
fn tree(name: &str, files: &[&str]) -> PathBuf {
    let top = fs::canonicalize(env::temp_dir())
        .unwrap()
        .join(format!("oso-dune-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&top);
    for file in files {
        let path = top.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "").unwrap();
    }
    top
}

#[test]
fn a_worktree_that_dune_passes_over_is_its_own_root() {
    let files = [
        "dune-project",
        ".claude/worktrees/a/dune-project",
        "_trees/b/dune-project",
        "trees/c/dune-project",
    ];
    let top = tree("worktree", &files);
    for own in [".claude/worktrees/a", "_trees/b"] {
        assert_eq!(dune_root(&top.join(own)), Some(top.join(own)));
    }
    assert_eq!(
        dune_root(&top.join("trees/c")),
        None,
        "built with the main tree"
    );
    assert_eq!(dune_root(&top), None, "the main tree itself");
    fs::remove_dir_all(top).unwrap();
}

#[test]
fn a_workspace_goes_before_a_project_as_dune_has_it() {
    let files = [
        "dune-project",
        ".a/own/dune-workspace",
        "outer/dune-workspace",
        "outer/.b/x/dune-project",
        "outer/.b/y/dune-workspace",
    ];
    let top = tree("workspace", &files);
    // The nearest workspace is the outermost one here, so dune takes it by itself.
    assert_eq!(dune_root(&top.join(".a/own")), None);
    for own in ["outer/.b/x", "outer/.b/y"] {
        assert_eq!(dune_root(&top.join(own)), Some(top.join(own)));
    }
    fs::remove_dir_all(top).unwrap();
}

/// A hidden directory above the main tree too says nothing, nor does a project with none above it.
#[test]
fn only_what_lies_between_the_two_counts() {
    let files = [
        ".hidden/main/dune-project",
        ".hidden/main/trees/a/dune-project",
        ".alone/b/dune-project",
        "none/dune-project",
        "none/.c/readme",
    ];
    let top = tree("between", &files);
    for own in [".hidden/main/trees/a", ".alone/b", "none/.c"] {
        assert_eq!(dune_root(&top.join(own)), None, "{own}");
    }
    fs::remove_dir_all(top).unwrap();
}
