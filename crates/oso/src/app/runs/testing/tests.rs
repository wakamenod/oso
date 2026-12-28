//! Tests of which test runs, and of the row that its command is (ADR 0361), in directories of their
//! own.
//!
//! Must not depend on: a tool; nothing is run.

use std::path::Path;

use oso_core::buffer::{Buffer, Mode};
use oso_core::editor::{Editor, NamedTest};
use oso_core::rope::Rope;
use oso_core::syntax::{Defun, DefunKind, Defuns, Highlights};

use super::super::offered::Row;
use super::super::program::Program;
use super::super::results::TestTool;
use super::super::test_command::Not;
use super::{Testing, Wanted, at_point, found, known_tests, past_indentation, why};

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

#[test]
fn the_cursor_before_a_line_s_text_is_on_what_the_line_has() {
    let text = Rope::from("a\n \t it b\n  \n");
    let at = |cursor| past_indentation(&text, cursor);
    assert_eq!([at(0), at(1)], [0, 1]);
    assert_eq!([at(2), at(4), at(5)], [5; 3]);
    // Past the first letter, blanks are the text's own.
    assert_eq!([at(7), at(8)], [7, 8]);
    assert_eq!([at(10), at(12), at(13)], [12, 12, 13]);
}

/// Else the key would say of a Dart test that it cannot run it, where it runs the last test again now.
#[test]
fn a_dart_file_is_one_with_no_tests_until_something_runs_them() {
    let known = |mode| {
        let text = "test('a', f)";
        let mut buffer = Buffer::from_text("a", text);
        buffer.set_mode(mode);
        let revision = buffer.revision();
        let mut defuns = Defuns::new();
        let (range, name, kind) = (0..text.len(), 5..8, DefunKind::Case);
        defuns.replace(0..text.len(), vec![Defun { range, name, kind }]);
        assert!(buffer.take_highlights(revision, Highlights::new(text.len())));
        assert!(buffer.take_defuns(revision, defuns));
        let editor = Editor::with_buffer(buffer);
        let id = editor.window().buffer();
        assert_eq!(editor.named_tests(id).unwrap().len(), 1);
        known_tests(&editor, id).unwrap().len()
    };
    assert_eq!([known(Mode::Dart), known(Mode::JavaScript)], [0, 1]);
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
        found(&self.0, &self.0.join(file), wanted, &[])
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
    let one = Wanted::One(test("adds", 0..1), 1);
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
    let one = Wanted::One(test("adds", 0..1), 1);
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
    assert!(
        testing
            .agreed
            .contains(&(here.into(), Program::Named("cargo")))
    );
    assert!(
        !testing
            .agreed
            .contains(&(there.into(), Program::Named("cargo")))
    );
    assert_eq!(testing.last.get(here), Some(&row));
}

/// A name that only running tells is no name to run: left to a tool, an empty one means every test.
#[test]
fn a_test_with_no_known_name_runs_nothing_in_any_language() {
    let project = Project::new(
        "unnamed",
        &[
            ("Cargo.toml", ""),
            ("go.mod", "module m\n"),
            ("src/lib.rs", ""),
        ],
    );
    let around = NamedTest {
        modules: vec!["a".into(), String::new()],
        ..test("b", 0..1)
    };
    for file in [
        "src/lib.rs",
        "a_test.go",
        "a.py",
        "a_spec.rb",
        "a.test.js",
        "a.ts",
        "a.md",
    ] {
        for unnamed in [test("", 0..1), around.clone()] {
            let runs = [".rs", ".go", ".py", ".rb", ".js", ".ts"]
                .iter()
                .any(|end| file.ends_with(end));
            let not = if runs { Not::Unnamed } else { Not::Language };
            let row = project.row(file, &Wanted::One(unnamed, 1));
            assert_eq!(row, Err(not), "{file}");
        }
    }
    assert!(why(Not::Unnamed).contains("C-c c f"));
}

/// The project's own Python is typed from the directory that the command runs in.
#[test]
fn a_python_row_says_the_path_of_its_program() {
    use std::os::unix::fs::PermissionsExt;
    let project = Project::new(
        "python",
        &[
            ("a/setup.py", ""),
            ("a/t/test_a.py", ""),
            (".venv/pyvenv.cfg", ""),
            (".venv/bin/python", ""),
        ],
    );
    for path in [
        "",
        ".venv",
        ".venv/bin",
        ".venv/bin/python",
        ".venv/pyvenv.cfg",
    ] {
        let mode = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(project.0.join(path), mode).unwrap();
    }
    let mut one = test("test_in", 0..1);
    one.modules = vec!["Adds".into()];
    let row = project.row("a/t/test_a.py", &Wanted::One(one, 1)).unwrap();
    let words = "-m unittest -v t.test_a.Adds.test_in";
    assert_eq!(row.text, format!("cd a && ../.venv/bin/python {words}"));
    assert_eq!(
        (row.file, &row.tests),
        ("unittest", &Some(TestTool::Unittest))
    );
    let all = project.row("a/notes.md", &Wanted::All).unwrap();
    assert_eq!(all.text, "cd a && ../.venv/bin/python -m unittest -v");
}
