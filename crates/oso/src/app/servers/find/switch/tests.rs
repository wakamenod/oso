//! Each check of a project's own switch, on files in a scratch directory.
//!
//! Must not depend on: the editor or a server; these look at files only.

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::PathBuf;

use super::*;
use crate::app::servers::find::{Where, program};
use crate::config::AlsoIn;

const SERVER: InProject = InProject {
    dir: "_opam/bin",
    program: "ocamllsp",
    args: &[],
    dir_first: true,
};

/// A fresh project for one test, with nothing in it.
fn project(name: &str) -> PathBuf {
    let dir = fs::canonicalize(env::temp_dir())
        .unwrap()
        .join(format!("oso-switch-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// A program at `path`.
fn program_at(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, "#!/bin/sh\n").unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// A project with a switch that has a server.
fn with_switch(name: &str) -> PathBuf {
    let root = project(name);
    program_at(&root.join("_opam/bin/ocamllsp"));
    root
}

/// That `found` is the server in `root`'s switch, with its directory first in its `PATH`: it differs
/// from the same program started as any other.
fn is_own(found: &Executable, root: &Path) {
    let path = root.join("_opam/bin/ocamllsp");
    assert_eq!(found.path(), path);
    assert_ne!(*found, Executable::absolute(path).unwrap());
}

/// What starts for `root`, `sh` standing in for the server on `PATH`, and what is said.
fn started(root: &Path) -> (Executable, Vec<String>) {
    let how = Where {
        in_project: vec![SERVER],
        when_there: None,
        command: vec!["sh".into()],
        also_in: AlsoIn::Nowhere,
        xcode: false,
    };
    let mut passed = Vec::new();
    let (found, _) = program(&how, root, &mut passed).unwrap();
    (found, passed)
}

/// That the server on `PATH` starts for `root`, as any other program does, and that `why` is said.
fn passed_over(root: &Path, why: &str) {
    let (found, passed) = started(root);
    // Equal only with no directory first.
    assert_eq!(found, Executable::from_path("sh", Some(root)).unwrap());
    assert_eq!(
        passed,
        [format!(
            "the project's _opam/bin/ocamllsp is not used: {why}"
        )]
    );
}

#[test]
fn the_switch_s_server_starts_with_its_own_directory_first() {
    let root = with_switch("own");
    let (found, passed) = started(&root);
    is_own(&found, &root);
    assert!(passed.is_empty(), "{passed:?}");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_server_that_is_a_link_in_the_project_keeps_the_switch_s_directory() {
    let root = project("link");
    program_at(&root.join("_opam/lib/server/ocamllsp.exe"));
    fs::create_dir_all(root.join("_opam/bin")).unwrap();
    symlink(
        "../lib/server/ocamllsp.exe",
        root.join("_opam/bin/ocamllsp"),
    )
    .unwrap();
    let (found, _) = started(&root);
    is_own(&found, &root);
    fs::remove_dir_all(root).unwrap();
}

/// A worktree has none, and is not given its main repository's.
#[test]
fn a_project_with_no_switch_gets_the_server_on_path() {
    let main = with_switch("main");
    let worktree = main.join("worktree");
    fs::create_dir_all(&worktree).unwrap();
    passed_over(&worktree, "_opam is not there");
    fs::create_dir_all(worktree.join("_opam/bin")).unwrap();
    passed_over(&worktree, "it is not there");
    fs::remove_dir_all(main).unwrap();
}

#[test]
fn a_link_out_of_the_project_is_no_switch() {
    let (root, other) = (project("out"), with_switch("other"));
    // As `opam switch link` makes it.
    symlink(other.join("_opam"), root.join("_opam")).unwrap();
    passed_over(&root, "_opam is no directory");
    fs::remove_file(root.join("_opam")).unwrap();

    fs::create_dir(root.join("_opam")).unwrap();
    symlink(other.join("_opam/bin"), root.join("_opam/bin")).unwrap();
    passed_over(&root, "_opam/bin is no directory");
    fs::remove_file(root.join("_opam/bin")).unwrap();

    fs::create_dir(root.join("_opam/bin")).unwrap();
    symlink(
        other.join("_opam/bin/ocamllsp"),
        root.join("_opam/bin/ocamllsp"),
    )
    .unwrap();
    passed_over(&root, "it leads outside the project");
    fs::remove_dir_all(root).unwrap();
    fs::remove_dir_all(other).unwrap();
}

#[test]
fn what_others_can_change_is_not_used() {
    let root = with_switch("others");
    for (at, why) in [
        ("_opam", "_opam: others can change it, or the way to it"),
        (
            "_opam/bin",
            "_opam/bin: others can change it, or the way to it",
        ),
        (
            "_opam/bin/ocamllsp",
            "others can change it, or the way to it",
        ),
    ] {
        let path = root.join(at);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o777)).unwrap();
        passed_over(&root, why);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    assert!(started(&root).1.is_empty(), "and as it was it is");
    fs::remove_dir_all(root).unwrap();
}

/// The system's own directories stand in for a switch of another user's, as no test can give a file
/// away.
#[test]
fn a_switch_of_another_user_s_is_not_used() {
    let system = InProject {
        dir: "usr/bin",
        program: "env",
        ..SERVER
    };
    let why = server(&system, Path::new("/")).unwrap_err();
    // Root itself, as in a container, owns them.
    if !oso_platform::privacy::is_this_users(&fs::metadata("/usr").unwrap()) {
        assert_eq!(why, "usr: another user owns it");
    }
}

/// Each start looks again: what changed since the last one counts.
#[test]
fn a_switch_changed_between_two_starts_is_judged_anew() {
    let (root, other) = (with_switch("anew"), with_switch("anew-other"));
    is_own(&started(&root).0, &root);

    fs::rename(root.join("_opam"), root.join("kept")).unwrap();
    passed_over(&root, "_opam is not there");
    symlink(other.join("_opam"), root.join("_opam")).unwrap();
    passed_over(&root, "_opam is no directory");
    fs::remove_file(root.join("_opam")).unwrap();
    fs::rename(root.join("kept"), root.join("_opam")).unwrap();
    is_own(&started(&root).0, &root);

    let file = root.join("_opam/bin/ocamllsp");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
    let (found, passed) = started(&root);
    assert_eq!(found, Executable::from_path("sh", Some(&root)).unwrap());
    assert!(
        passed[0].ends_with("is not an executable file"),
        "{passed:?}"
    );
    fs::remove_dir_all(root).unwrap();
    fs::remove_dir_all(other).unwrap();
}

#[test]
fn a_directory_that_path_cannot_name_is_not_used() {
    let root = with_switch("a:b");
    passed_over(
        &root,
        "a PATH cannot name its directory, which has a `:` in its path",
    );
    fs::remove_dir_all(root).unwrap();
}

/// The `dune` of builds and tests is judged as the server is, with no other in its place.
#[test]
fn the_switch_s_dune_starts_with_its_directory_first_or_not_at_all() {
    let root = project("dune");
    assert!(!has_switch(&root));
    program_at(&root.join("_opam/bin/dune"));
    assert!(has_switch(&root));
    let found = of_switch(&root, "dune").unwrap();
    let path = root.join("_opam/bin/dune");
    assert_eq!(found.path(), path);
    assert_ne!(found, Executable::absolute(&path).unwrap());

    fs::rename(root.join("_opam"), root.join("kept")).unwrap();
    symlink("/nowhere", root.join("_opam")).unwrap();
    assert!(has_switch(&root), "a link that leads nowhere is one too");
    let why = of_switch(&root, "dune").unwrap_err();
    assert_eq!(
        why,
        "the project's _opam/bin/dune is not used: _opam is no directory"
    );
    fs::remove_dir_all(root).unwrap();
}
