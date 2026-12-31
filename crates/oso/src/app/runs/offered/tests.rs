//! Tests of what a project's files offer (ADR 0361), in directories of their own.
//!
//! Must not depend on: a tool, or what a program does; nothing is run.

use std::path::PathBuf;

use super::super::program::Program;
use super::{Ran, Row, bytes_of, package_program, read};

/// A project in a directory of its own, removed at the end.
struct Project(PathBuf);

impl Project {
    fn new(name: &str) -> Self {
        let base = std::env::temp_dir().canonicalize().unwrap();
        let root = base.join(format!("oso-offered-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir(&root).unwrap();
        Self(root)
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.0.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn rows(&self, from: &str) -> Vec<Row> {
        read(&self.0, &self.0.join(from), "macos")
    }

    fn texts(&self, from: &str) -> Vec<String> {
        self.rows(from).into_iter().map(|row| row.text).collect()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn each_file_offers_what_a_person_would_type_and_runs_with_words_of_its_own() {
    let project = Project::new("kinds");
    project.write("Justfile", "ci:\n    true\n");
    project.write("Makefile", "all:\n\ttrue\n");
    project.write("package.json", r#"{"scripts":{"build":"tsc"}}"#);
    project.write("Cargo.toml", "");
    project.write("go.mod", "");
    let rows = project.rows("");
    let texts: Vec<&str> = rows.iter().map(|row| row.text.as_str()).collect();
    assert_eq!(
        texts,
        [
            "just ci",
            "make all",
            "npm run build",
            "cargo build",
            "cargo test",
            "go build ./...",
            "go test ./...",
        ]
    );
    let [just, make, npm, ..] = &rows[..] else {
        panic!("{rows:?}");
    };
    assert_eq!(just.program, Program::Named("just"));
    assert_eq!(just.words, ["ci"]);
    assert_eq!(
        (make.program.to_string().as_str(), &make.words[..]),
        ("make", &["all".to_owned()][..])
    );
    assert_eq!(npm.words, ["run", "build"]);
    assert!(
        rows.iter()
            .all(|row| row.directory(&project.0) == project.0)
    );
}

#[test]
fn the_nearest_directory_that_offers_something_comes_before_the_root() {
    let project = Project::new("nearer");
    project.write("justfile", "ci:\n    true\n");
    project.write("web/package.json", r#"{"scripts":{"test":"x"}}"#);
    project.write("web/src/deep/a.ts", "");
    project.write("a b/Cargo.toml", "");
    let rows = project.rows("web/src/deep");
    assert_eq!(rows[0].text, "cd web && npm run test");
    assert_eq!(rows[0].directory(&project.0), project.0.join("web"));
    assert_eq!(rows[1].text, "just ci");
    assert_eq!(rows.len(), 2);
    // A name that a shell would read as two words is not offered.
    assert_eq!(project.texts("a b"), ["just ci"]);
    // A buffer outside the root takes the root's alone.
    assert_eq!(project.texts("/"), ["just ci"]);
}

#[test]
fn a_file_outside_the_root_or_not_a_regular_one_is_not_read() {
    let project = Project::new("inside");
    let outside = Project::new("outside");
    outside.write("justfile", "steal:\n    true\n");
    let link = std::os::unix::fs::symlink::<PathBuf, PathBuf>;
    link(outside.0.join("justfile"), project.0.join("justfile")).unwrap();
    std::fs::create_dir(project.0.join("Makefile")).unwrap();
    link(PathBuf::from("/dev/zero"), project.0.join("package.json")).unwrap();
    assert!(project.rows("").is_empty());
    // One that a link in the project leads to, there too, is.
    project.write("real/x", "ci:\n    true\n");
    std::fs::remove_file(project.0.join("justfile")).unwrap();
    link(project.0.join("real/x"), project.0.join("justfile")).unwrap();
    assert_eq!(project.texts(""), ["just ci"]);
    assert!(bytes_of(&project.0.join("none"), &project.0).is_none());
}

#[test]
fn one_lock_file_chooses_the_program_and_none_or_several_leave_npm() {
    let with = |files: &[&str]| package_program(|file| files.contains(&file));
    assert_eq!(with(&[]), "npm");
    assert_eq!(with(&["package-lock.json"]), "npm");
    assert_eq!(with(&["pnpm-lock.yaml"]), "pnpm");
    assert_eq!(with(&["yarn.lock"]), "yarn");
    assert_eq!(with(&["bun.lock", "bun.lockb"]), "bun");
    assert_eq!(with(&["yarn.lock", "pnpm-lock.yaml"]), "npm");
}

#[test]
fn the_file_read_is_the_one_that_its_tool_takes() {
    let make = Project::new("make");
    make.write("Makefile", "c:\n");
    assert_eq!(make.texts(""), ["make c"]);
    // `make` goes on to no other once one is there, even if it cannot read it.
    std::fs::create_dir(make.0.join("GNUmakefile")).unwrap();
    assert!(make.texts("").is_empty());
    let just = Project::new("just");
    just.write("JustFile", "a:\n");
    assert_eq!(just.texts(""), ["just a"]);
    // `just` refuses to choose between two.
    just.write(".justfile", "b:\n");
    assert!(just.texts("").is_empty());
    let cargo = Project::new("cargo");
    let link = std::os::unix::fs::symlink::<&str, PathBuf>;
    link("/none", cargo.0.join("Cargo.toml")).unwrap();
    assert!(cargo.texts("").is_empty());
}

#[test]
fn a_command_comes_back_as_what_it_was_when_it_ran_last() {
    let project = Project::new("ran");
    project.write("web/package.json", r#"{"scripts":{"test":"x"}}"#);
    let row = &project.rows("web")[0];
    let text = row.text.as_str();
    assert_eq!(text, "cd web && npm run test");
    let kept = [text.to_owned(), "make".to_owned()];
    let (root, mut ran) = (project.0.as_path(), Ran::default());
    ran.note(root, text, Some(row), &kept);
    ran.note(root, "make", None, &kept);
    // Wherever it is picked: no file is asked again, and it goes to no shell.
    assert_eq!(ran.of(root, text), Some(row));
    assert_eq!(ran.of(root, "make"), None);
    assert_eq!(ran.of(&root.join("web"), text), None, "another root's");
    // The person typed the same since: it is theirs from then on.
    ran.note(root, text, None, &kept);
    assert_eq!(ran.of(root, text), None);
    // One that the prompt lists no more is kept no more.
    ran.note(root, text, Some(row), &kept);
    ran.note(root, "make", None, &kept[1..]);
    assert!(ran.0.is_empty());
}

/// dune would go on up to the project around it, so its root is told.
#[test]
fn a_dune_project_offers_its_build_and_tests_at_its_outermost_root() {
    let project = Project::new("dune");
    project.write("dune-project", "(lang dune 3.0)");
    project.write("vendor/x/dune-project", "");
    project.write("vendor/x/x.ml", "");
    let all = ["dune build --root .", "dune test --root ."];
    assert_eq!(project.texts("vendor/x"), all);
    assert_eq!(project.rows("")[0].file, "dune-project");

    // One deeper than the project's root, and a workspace, which goes before a project.
    let project = Project::new("dune-below");
    project.write("app/dune-project", "");
    project.write("app/lib/dune-workspace", "");
    project.write("app/lib/deep/dune-project", "");
    let below = |at: &str| all.map(|row| format!("cd {at} && {row}"));
    assert_eq!(project.texts("app/bin"), below("app"));
    assert_eq!(project.texts("app/lib/deep"), below("app/lib"));
    assert!(project.texts("").is_empty());
}

/// Whatever is at `_opam`, no other dune runs in its place.
#[test]
fn a_project_with_a_switch_runs_the_dune_in_it() {
    let project = Project::new("dune-switch");
    project.write("app/dune-project", "");
    project.write("_opam/bin/dune", "");
    let rows = project.rows("app");
    assert_eq!(rows[0].text, "cd app && ../_opam/bin/dune build --root .");
    assert!(rows.iter().all(|row| row.program == Program::Dune));
}
