//! Tests of which test runs, and of the row that its command is (ADR 0361), in directories of their
//! own.
//!
//! Must not depend on: a tool; nothing is run.

use std::path::Path;

use oso_core::editor::NamedTest;

use super::super::offered::Row;
use super::super::results::TestTool;
use super::super::test_command::Not;
use super::{Testing, Wanted, at_point, found};

fn test(name: &str, range: std::ops::Range<usize>) -> NamedTest {
    NamedTest {
        name: name.into(),
        modules: Vec::new(),
        range,
        call: false,
    }
}

#[test]
fn the_test_at_the_cursor_runs_else_the_one_above() {
    let tests = [test("a", 10..20), test("b", 30..40)];
    let name = |cursor| at_point(&tests, cursor).map(|at| tests[at].name.as_str());
    assert_eq!(name(9), None);
    assert_eq!([name(10), name(20), name(29)], [Some("a"); 3]);
    assert_eq!([name(30), name(99)], [Some("b"); 2]);
    assert_eq!(at_point(&[], 5), None);
}

/// A project in a directory of its own, removed at the end.
struct Project(std::path::PathBuf);

impl Project {
    fn new(name: &str, files: &[(&str, &str)]) -> Self {
        let base = std::env::temp_dir().canonicalize().unwrap();
        let root = base.join(format!("oso-testing-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for (path, text) in files {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        Self(root)
    }

    fn row(&self, file: &str, wanted: &Wanted) -> Result<Row, Not> {
        found(&self.0, &self.0.join(file), wanted)
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The row reads as a person would type it, and its words go as they are.
#[test]
fn the_row_says_what_runs_where_and_its_words_are_not_quoted() {
    let project = Project::new(
        "row",
        &[
            ("a/Cargo.toml", ""),
            ("a/src/lib.rs", ""),
            ("go.mod", "// one\nmodule ex.com/m // two\n\ngo 1.27\n"),
            ("sub/s_test.go", ""),
            ("b c/Cargo.toml", ""),
            ("b c/src/lib.rs", ""),
        ],
    );
    let one = Wanted::One(test("adds", 0..1));
    let row = project.row("a/src/x.rs", &one).unwrap();
    assert_eq!(row.text, "cd a && cargo test --lib -- x::adds --exact");
    assert_eq!(row.words, ["test", "--lib", "--", "x::adds", "--exact"]);
    assert_eq!(row.tests, Some(TestTool::Cargo));
    assert_eq!(row.directory(Path::new("/w")), Path::new("/w/a"));

    let both = Wanted::File(vec![test("TestA", 0..1), test("TestB", 2..3)]);
    let row = project.row("sub/s_test.go", &both).unwrap();
    assert_eq!(row.text, "go test -json -run '^(TestA|TestB)$' ./sub");
    assert_eq!(
        row.words,
        ["test", "-json", "-run", "^(TestA|TestB)$", "./sub"]
    );
    let go = TestTool::Go {
        at: project.0.display().to_string(),
        module: "ex.com/m".into(),
    };
    assert_eq!(row.tests, Some(go));

    let all = project.row("a/notes.md", &Wanted::All).unwrap();
    assert_eq!(all.text, "cd a && cargo test --workspace --no-fail-fast");
    // A row does not say a directory whose name a shell would take apart.
    assert_eq!(project.row("b c/src/x.rs", &one), Err(Not::Unclear));
}

/// A `Cargo.toml` that is a link out of the project is none of the project's.
#[test]
fn a_package_outside_the_root_is_not_taken() {
    let other = Project::new("other", &[("Cargo.toml", ""), ("src/lib.rs", "")]);
    let project = Project::new("linked", &[("src/lib.rs", "")]);
    std::os::unix::fs::symlink(other.0.join("Cargo.toml"), project.0.join("Cargo.toml")).unwrap();
    let one = Wanted::One(test("adds", 0..1));
    assert_eq!(project.row("src/lib.rs", &one), Err(Not::Package));
}

#[test]
fn a_command_that_ran_is_agreed_to_and_kept_for_its_project_alone() {
    let project = Project::new("ran", &[("Cargo.toml", ""), ("src/lib.rs", "")]);
    let row = project.row("src/lib.rs", &Wanted::All).unwrap();
    let mut testing = Testing::default();
    let (here, there) = (Path::new("/w"), Path::new("/v"));
    let mut plain = row.clone();
    plain.tests = None;
    testing.ran(here, &plain);
    assert!(testing.agreed.is_empty() && testing.last.is_empty());
    testing.ran(here, &row);
    assert!(testing.agreed.contains(&(here.into(), "cargo")));
    assert!(!testing.agreed.contains(&(there.into(), "cargo")));
    assert_eq!(testing.last.get(here), Some(&row));
}
