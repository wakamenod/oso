//! Tests of the command that runs a dune project's tests, in directories of their own.
//!
//! Must not depend on: dune, or what a program does; nothing is run.

use std::path::PathBuf;

use oso_core::editor::NamedTest;

use super::*;

/// A project in a directory of its own, removed at the end.
struct Project(PathBuf);

impl Project {
    fn new(name: &str, files: &[(&str, &str)]) -> Self {
        let base = std::env::temp_dir().canonicalize().unwrap();
        let root = base.join(format!("oso-ocaml-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for (path, text) in files {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        Self(root)
    }

    /// The words of the command, and where it runs from the root.
    fn words(&self, file: &str, which: Which<'_>) -> Result<(String, PathBuf), Not> {
        let (command, tool) = command(&self.0, &self.0, &self.0.join(file), (which, None))?;
        assert_eq!(tool, TestTool::Dune);

        let at = command.directory.strip_prefix(&self.0).unwrap();
        Ok((command.words.join(" "), at.to_path_buf()))
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_file_is_asked_for_by_its_path_where_dune_surely_takes_one() {
    let whole = "test --root . --force";
    for (lang, installed, asked) in [
        ("(lang dune 3.22)", None, "test/a.ml"),
        ("(lang dune 3.0)", None, "test"),
        ("(lang dune 3.0)", Some("dune.3.25.0"), "test/a.ml"),
        ("(lang dune 4.0)", Some("dune.3.9.1"), "test"),
        ("not one", Some("dune-rpc.3.25.0"), "test"),
    ] {
        let mut files = vec![("app/dune-project", lang), ("app/test/a.ml", "")];
        let package = installed.map(|of| format!("_opam/.opam-switch/packages/{of}/opam"));
        files.extend(package.as_deref().map(|path| (path, "")));
        let project = Project::new("versions", &files);
        let at = || PathBuf::from("app");
        let file = project
            .words("app/test/a.ml", Which::File(&[]))
            .ok()
            .unwrap();
        assert_eq!(
            file,
            (format!("{whole} {asked}"), at()),
            "{lang} {installed:?}"
        );
        let all = project.words("app/test/a.ml", Which::All).ok().unwrap();
        assert_eq!(all, (whole.to_owned(), at()));
    }
}

#[test]
fn a_file_at_dunes_root_and_names_that_no_command_takes() {
    let project = Project::new(
        "names",
        &[("dune-project", ""), ("a.ml", ""), ("b c/d.ml", "")],
    );
    let said = |file: &str| project.words(file, Which::File(&[]));
    assert_eq!(said("a.ml").ok().unwrap().0, "test --root . --force .");
    assert!(matches!(said("b c/d.ml"), Err(Not::Unclear)));
    let none = Project::new("none", &[("a.ml", "")]);
    assert!(matches!(none.words("a.ml", Which::All), Err(Not::Said(_))));
}

#[test]
fn a_version_is_read_from_what_dune_writes() {
    assert_eq!(lang("(lang dune 3.22)\n(name x)"), Some((3, 22)));
    assert_eq!(lang("( lang  dune 2.9 )"), Some((2, 9)));
    assert_eq!(version("3.25.0~alpha1"), Some((3, 25)));
    for no in [
        "",
        "(name x)",
        "(lang coq 0.8)",
        "(lang dune)",
        "(lang dune next)",
    ] {
        assert_eq!(lang(no), None, "{no:?}");
    }
}

/// alcotest's one test, in the only program that dune names for the file; else the whole file.
#[test]
fn one_test_runs_alone_where_its_program_is_sure() {
    let files = [
        ("app/dune-project", "(lang dune 3.22)"),
        ("app/t/a.ml", ""),
        ("app/t/b.ml", ""),
        ("app/t/dune", "(test (name a) (libraries alcotest))"),
        ("app/c.ml", ""),
        ("app/dune", "(tests (names c d))"),
    ];
    let project = Project::new("alone", &files);
    let test = NamedTest {
        name: "two".to_owned(),
        modules: vec!["a.b".to_owned()],
        range: 0..1,
        call: true,
        arguments: None,
    };
    let asked = |file: &str, number| {
        let file = project.0.join(file);
        let which = (Which::One(&test), number);
        let (command, tool) = command(&project.0, &project.0, &file, which).ok().unwrap();
        (command.words.join(" "), tool)
    };
    let alone = || TestTool::Alcotest("a.b two".to_owned());
    let words = |program: &str| format!(r"exec --root . {program} -- test ^a\.b$ 1");
    assert_eq!(asked("app/t/a.ml", Some(1)), (words("./t/a.exe"), alone()));
    assert_eq!(asked("app/c.ml", Some(1)), (words("./c.exe"), alone()));
    let whole = |file: &str| (format!("test --root . --force {file}"), TestTool::Dune);
    assert_eq!(asked("app/t/a.ml", None), whole("t/a.ml"));
    assert_eq!(
        asked("app/t/b.ml", Some(1)),
        whole("t/b.ml"),
        "a module of a's"
    );
}
