//! The main repository that counts for a worktree, and a buffer's package as it is kept.
//!
//! Must not depend on: the editor or a server; these look at files only.

use super::*;

/// A worktree's main repository is looked in for an SDK's link only when it is trusted and
/// records the worktree back (ADR 0343).
#[test]
fn a_main_repository_counts_only_once_trusted_and_recording_the_worktree() {
    use std::fs;
    let dir = fs::canonicalize(std::env::temp_dir())
        .unwrap()
        .join(format!("oso-near-{}-main", std::process::id()));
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

/// A package goes by its path in the main repository, so that a worktree's is the same one.
#[test]
fn a_worktree_s_package_is_its_main_repository_s() {
    use std::fs;
    let dir = fs::canonicalize(std::env::temp_dir())
        .unwrap()
        .join(format!("oso-near-{}-place", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let (main, tree) = (dir.join("main"), dir.join("tree"));
    let entry = main.join(".git/worktrees/tree");
    fs::create_dir_all(&entry).unwrap();
    fs::write(
        entry.join("gitdir"),
        format!("{}\n", tree.join(".git").display()),
    )
    .unwrap();
    for root in [&main, &tree] {
        fs::create_dir_all(root.join("packages/app/lib")).unwrap();
        fs::write(root.join("packages/app/pubspec.yaml"), "").unwrap();
    }
    fs::write(tree.join(".git"), format!("gitdir: {}\n", entry.display())).unwrap();
    let near = |root: &Path, directory: &str, trusted: &[&PathBuf]| Near {
        from: Some(root.join(directory)),
        trusted: trusted.iter().map(|root| (*root).clone()).collect(),
    };
    let lib = "packages/app/lib";
    let of_main = near(&main, lib, &[&main]).place(&main).unwrap();
    assert_eq!(of_main.name, "app");
    assert_eq!(Path::new(&of_main.package.path), Path::new("packages/app"));
    assert_eq!(near(&tree, lib, &[&main]).place(&tree), Ok(of_main.clone()));
    // Not one that is not trusted: the worktree's own then.
    let own = near(&tree, lib, &[&tree]).place(&tree).unwrap();
    assert_eq!(Path::new(&own.package.root), tree);
    let none = near(&main, "packages", &[&main]).place(&main);
    assert!(none.unwrap_err().starts_with("No pubspec.yaml"));
    assert!(in_package(&main.join(lib), &main));
    assert!(!in_package(&main.join("packages"), &main));
    assert!(!in_package(&main.join("gone"), &main));
    fs::remove_dir_all(dir).unwrap();
}
