//! Tests of the gate's memory of what each project was told.
//!
//! Must not depend on: the editor or a server.

use super::*;

/// An absolute path on this system.
fn at(path: &str) -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(format!("C:{path}"))
    } else {
        PathBuf::from(path)
    }
}

#[test]
fn a_note_is_said_once_a_project() {
    let said = Said::default();
    let gate = said.clone();
    assert!(gate.first(&at("/p"), "shellcheck is not installed: no lint"));
    assert!(!said.first(&at("/p"), "shellcheck is not installed: no lint"));
    assert!(said.first(&at("/p"), "shfmt is not installed: no formatting"));
    assert!(said.first(&at("/q"), "shellcheck is not installed: no lint"));
}

/// A worktree's main repository is looked in for an SDK's link only when it is trusted and
/// records the worktree back (ADR 0343).
#[test]
fn a_main_repository_counts_only_once_trusted_and_recording_the_worktree() {
    use std::fs;
    let dir = fs::canonicalize(std::env::temp_dir())
        .unwrap()
        .join(format!("oso-gate-{}-main", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let (main, tree) = (dir.join("main"), dir.join("tree"));
    let entry = main.join(".git/worktrees/tree");
    fs::create_dir_all(&entry).unwrap();
    fs::create_dir_all(&tree).unwrap();
    fs::write(tree.join(".git"), format!("gitdir: {}\n", entry.display())).unwrap();
    let recorded = format!("{}\n", tree.join(".git").display());
    fs::write(entry.join("gitdir"), recorded).unwrap();
    let near = |trusted: &[&PathBuf]| Near {
        from: None,
        trusted: trusted.iter().map(|root| (*root).clone()).collect(),
    };
    assert_eq!(near(&[&tree]).main(&tree, None), None, "not trusted");
    assert_eq!(near(&[&main]).main(&tree, None), Some(main.clone()));
    assert_eq!(near(&[&main]).main(&main, None), None, "no worktree");
    fs::write(entry.join("gitdir"), "/elsewhere/.git\n").unwrap();
    assert_eq!(near(&[&main]).main(&tree, None), None, "not recorded back");
    fs::remove_dir_all(dir).unwrap();
}
