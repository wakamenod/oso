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

/// A project with an environment, and a Python outside it that its link leads to.
struct Linked {
    base: PathBuf,
}

impl Linked {
    fn new(name: &str) -> Self {
        let base = std::env::temp_dir().canonicalize().unwrap();
        let base = base.join(format!("oso-interpreter-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let linked = Self { base };
        for directory in ["w/.venv/bin", "tools"] {
            fs::create_dir_all(linked.at(directory)).unwrap();
        }
        for directory in ["", "w", "w/.venv", "w/.venv/bin", "tools"] {
            linked.mode(directory, 0o755);
        }
        for file in ["w/.venv/pyvenv.cfg", "tools/python3"] {
            fs::write(linked.at(file), "").unwrap();
            linked.mode(file, 0o755);
        }
        linked.link("tools/python3", "w/.venv/bin/python");
        linked
    }

    fn at(&self, path: &str) -> PathBuf {
        self.base.join(path)
    }

    fn mode(&self, path: &str, mode: u32) {
        fs::set_permissions(self.at(path), fs::Permissions::from_mode(mode)).unwrap();
    }

    /// Makes `from` a link to `to`, in place of what is there.
    fn link(&self, to: &str, from: &str) {
        let _ = fs::remove_file(self.at(from));
        std::os::unix::fs::symlink(self.at(to), self.at(from)).unwrap();
    }

    /// The path that would run, below the project, or why none does.
    fn found(&self) -> Result<String, String> {
        let found = interpreter(&self.at("w"), "the project's")?;
        let below = found.path().strip_prefix(self.at("w")).unwrap();
        Ok(below.display().to_string())
    }

    fn refused(&self, why: &str) {
        let said = self.found().unwrap_err();
        assert!(said.contains(why), "{said}, not {why}");
    }
}

impl Drop for Linked {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

const PYTHON: &str = ".venv/bin/python";

/// By the link's own path, by which Python finds the environment.
#[test]
fn an_interpreter_outside_the_root_runs_by_its_link() {
    let linked = Linked::new("outside");
    assert_eq!(linked.found().as_deref(), Ok(PYTHON));
    linked.link("tools/python3", "tools/python");
    linked.link("tools/python", "w/.venv/bin/python3");
    linked.link("w/.venv/bin/python3", "w/.venv/bin/python");
    assert_eq!(linked.found().as_deref(), Ok(PYTHON), "a link to a link");
    // As Homebrew's directories are.
    linked.mode("tools", 0o775);
    linked.mode("tools/python3", 0o775);
    assert_eq!(linked.found().as_deref(), Ok(PYTHON), "a group's");
}

#[test]
fn an_interpreter_that_every_user_can_change_does_not_run() {
    let linked = Linked::new("anyone");
    for (path, mode) in [("tools", 0o755), ("tools/python3", 0o755)] {
        linked.mode(path, 0o777);
        linked.refused("others can change it");
        linked.mode(path, mode);
    }
    assert_eq!(linked.found().as_deref(), Ok(PYTHON));
    linked.mode("tools/python3", 0o644);
    linked.refused("cannot be run");
    linked.link("tools", "w/.venv/bin/python");
    linked.refused("not a regular file");
    linked.link("gone", "w/.venv/bin/python");
    linked.refused("leads nowhere");
    fs::remove_file(linked.at("w/.venv/bin/python")).unwrap();
    linked.refused("not there");
}

/// What the project holds is held to more: not even a group may change it.
#[test]
fn an_environment_that_a_group_can_change_gives_no_interpreter() {
    let linked = Linked::new("group");
    for path in ["w/.venv", "w/.venv/bin", "w/.venv/pyvenv.cfg", "w"] {
        linked.mode(path, 0o775);
        linked.refused("others can change it");
        linked.mode(path, 0o755);
    }
    // One that is a copy, or leads elsewhere in the project, is the project's too.
    fs::copy(linked.at("tools/python3"), linked.at("w/python3")).unwrap();
    linked.link("w/python3", "w/.venv/bin/python");
    assert_eq!(linked.found().as_deref(), Ok(PYTHON));
    linked.mode("w/python3", 0o775);
    linked.refused("others can change it");
}

#[test]
fn an_environment_that_is_a_link_or_has_no_settings_gives_none() {
    let linked = Linked::new("links");
    fs::rename(linked.at("w/.venv/bin"), linked.at("w/bin")).unwrap();
    linked.link("w/bin", "w/.venv/bin");
    linked.refused("bin is no directory");
    fs::remove_file(linked.at("w/.venv/bin")).unwrap();
    fs::rename(linked.at("w/bin"), linked.at("w/.venv/bin")).unwrap();
    fs::rename(linked.at("w/.venv"), linked.at("w/other")).unwrap();
    linked.link("w/other", "w/.venv");
    linked.refused(".venv is no directory");
    fs::rename(linked.at("w/other"), linked.at("tools/venv")).unwrap();
    linked.link("tools/venv", "w/.venv");
    linked.refused("outside the project");
    fs::remove_file(linked.at("w/.venv")).unwrap();
    linked.refused("not there");
    fs::rename(linked.at("tools/venv"), linked.at("w/.venv")).unwrap();
    assert_eq!(linked.found().as_deref(), Ok(PYTHON));
    fs::remove_file(linked.at("w/.venv/pyvenv.cfg")).unwrap();
    linked.refused("pyvenv.cfg");
}
