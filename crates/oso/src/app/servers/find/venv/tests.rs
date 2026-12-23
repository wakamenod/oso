//! Which environment a worktree is given, on directories in a scratch directory.
//!
//! Must not depend on: the editor or a server; these look at files only.

use super::*;
use std::os::unix::fs::{PermissionsExt, symlink};

/// A main repository and a worktree, and what the main repository's `.venv` holds.
struct Trees {
    dir: PathBuf,
    main: PathBuf,
    tree: PathBuf,
}

impl Trees {
    fn new(name: &str) -> Self {
        let dir = fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("oso-venv-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let (main, tree) = (dir.join("main"), dir.join("tree"));
        fs::create_dir_all(&main).unwrap();
        fs::create_dir_all(&tree).unwrap();
        Self { dir, main, tree }
    }

    fn environment(&self, at: &str) -> PathBuf {
        let venv = self.dir.join(at);
        fs::create_dir_all(&venv).unwrap();
        fs::write(venv.join("pyvenv.cfg"), "home = /made/up\n").unwrap();
        venv
    }

    /// What the worktree is given, and what `*LSP*` says.
    fn given(&self) -> (Option<PathBuf>, String) {
        let mut notes = Vec::new();
        let given = main_venv(&self.tree, Some(&self.main), &mut notes);
        (given, notes.join("; "))
    }
}

impl Drop for Trees {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn a_worktree_with_none_is_given_the_main_repository_s() {
    let trees = Trees::new("given");
    assert_eq!(trees.given(), (None, String::new()), "neither has one");
    let venv = trees.environment("main/.venv");
    let (given, said) = trees.given();
    assert_eq!(given, Some(venv.clone()));
    assert!(said.contains(venv.to_str().unwrap()), "{said}");

    let mut notes = Vec::new();
    assert_eq!(main_venv(&trees.tree, None, &mut notes), None);
    assert!(notes.is_empty(), "no main repository, or one not trusted");

    // Its own is the server's to find, whatever it is.
    symlink("nowhere", trees.tree.join(".venv")).unwrap();
    assert_eq!(trees.given(), (None, String::new()));
}

#[test]
fn an_environment_that_fails_a_check_is_not_given_and_says_why() {
    let trees = Trees::new("checked");
    let venv = trees.main.join(".venv");
    let refused = |why: &str| {
        let (given, said) = trees.given();
        assert_eq!(given, None, "{why}");
        assert!(
            said.contains("is not used: ") && said.contains(why),
            "{said}"
        );
    };
    fs::write(&venv, "").unwrap();
    refused("it is not a directory");
    fs::remove_file(&venv).unwrap();

    let outside = trees.environment("outside");
    symlink(&outside, &venv).unwrap();
    refused("it leads outside the project");
    fs::remove_file(&venv).unwrap();

    fs::create_dir(&venv).unwrap();
    refused("its pyvenv.cfg: it is not there");

    trees.environment("main/.venv");
    fs::set_permissions(&venv, fs::Permissions::from_mode(0o777)).unwrap();
    refused("others can change it");
    fs::set_permissions(&venv, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(trees.given().0, Some(venv));
}
