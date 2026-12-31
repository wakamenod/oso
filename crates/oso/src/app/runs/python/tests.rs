//! Tests of the commands that run Python's tests (ADR 0361, step 5). What each does was tried with
//! Python 3.15.2 and pytest 9.2.0 on small projects.
//!
//! Must not depend on: a Python installed, or a process.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::slice;

use oso_core::editor::NamedTest;

use super::{Not, TestTool, Which, command, is_project};

struct Project(PathBuf);

impl Project {
    fn new(name: &str, files: &[&str]) -> Self {
        let base = std::env::temp_dir().canonicalize().unwrap();
        let root = base.join(format!("oso-py-command-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let project = Self(root);
        fs::create_dir_all(&project.0).unwrap();
        fs::set_permissions(&project.0, fs::Permissions::from_mode(0o755)).unwrap();
        for file in files {
            project.write(file, "");
        }
        project
    }

    fn write(&self, file: &str, text: &str) {
        let path = self.0.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        for path in path.ancestors().take_while(|path| *path != self.0) {
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    fn environment(&self, with: &[&str]) {
        for file in ["pyvenv.cfg", "bin/python"].iter().chain(with) {
            self.write(&format!(".venv/{file}"), "");
        }
    }

    /// The directory below the root and the words, as `a$ -m unittest -v`.
    fn shown(&self, file: &str, which: Which<'_>) -> Result<String, Not> {
        let (found, tool) = command(&self.0, &self.0, &self.0.join(file), which, &[])?;
        let pytest = found.words[1] == "pytest";
        assert_eq!(tool == TestTool::Pytest, pytest);
        let below = found.directory.strip_prefix(&self.0).unwrap();
        Ok(format!("{}$ {}", below.display(), found.words.join(" ")))
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn test(modules: &[&str], name: &str) -> NamedTest {
    NamedTest {
        name: name.to_owned(),
        modules: modules.iter().map(|name| (*name).to_owned()).collect(),
        range: 0..1,
        call: false,
        arguments: None,
    }
}

const PYTEST: &str = "lib/python3.15/site-packages/pytest/__init__.py";

#[test]
fn pytest_runs_where_the_environment_has_it() {
    let project = Project::new("pytest", &["conftest.py", "a/pyproject.toml"]);
    project.environment(&[PYTEST]);
    let inner = test(&["TestIn"], "test_in");
    let plain = test(&[], "test_a");
    let file = "t/test_a.py";
    let shown = |file, which| project.shown(file, which).unwrap();
    let at = "$ -m pytest t/test_a.py";
    assert_eq!(
        shown(file, Which::One(&inner)),
        format!("{at}::TestIn::test_in")
    );
    assert_eq!(shown(file, Which::One(&plain)), format!("{at}::test_a"));
    assert_eq!(shown(file, Which::File(slice::from_ref(&inner))), at);
    assert_eq!(shown(file, Which::All), "$ -m pytest");
    let below = shown("a/t/test_b.py", Which::One(&plain));
    assert_eq!(below, "a$ -m pytest t/test_b.py::test_a");
}

#[test]
fn unittest_runs_where_there_is_no_pytest() {
    let project = Project::new("unittest", &["a/setup.py"]);
    let inner = test(&["Adds"], "test_in");
    let shown = |file, which| project.shown(file, which);
    let ok = |words: &str| Ok(format!("$ -m unittest -v{words}"));
    let file = "t/test_a.py";
    assert_eq!(
        shown(file, Which::One(&inner)),
        ok(" t.test_a.Adds.test_in")
    );
    let all = [inner.clone()];
    assert_eq!(shown(file, Which::File(&all)), ok(" t.test_a"));
    assert_eq!(shown("t/__init__.py", Which::File(&all)), ok(" t"));
    assert_eq!(shown(file, Which::All), ok(""));
    assert_eq!(shown(file, Which::File(&[])), Err(Not::Tests));
    let plain = test(&[], "test_a");
    assert_eq!(shown(file, Which::One(&plain)), Err(Not::Function));
    // `unittest` takes a module's name, and this file has none.
    assert_eq!(shown("t/test-a.py", Which::File(&all)), Err(Not::Unclear));
    let is_project = |file| is_project(&project.0, &project.0, &project.0.join(file));
    assert!(is_project("a/notes.md") && !is_project("notes.md"));
}

#[test]
fn a_project_of_pytest_s_without_one_has_no_command() {
    let project = Project::new("missing", &["conftest.py"]);
    let all = [test(&["A"], "test_a")];
    let why = |project: &Project| match project.shown("t/test_a.py", Which::File(&all)) {
        Err(Not::Said(why)) => why,
        other => panic!("{other:?}"),
    };
    assert!(why(&project).contains("no .venv"));
    project.environment(&[]);
    assert!(why(&project).contains(".venv has none"));
    let settings = Project::new("settings", &[]);
    settings.write("pyproject.toml", "[tool.pytest.ini_options]\n");
    assert!(why(&settings).contains("uses pytest"));
}

/// A path or a name that a tool would take for more than that is none.
#[test]
fn an_odd_path_or_name_has_no_command() {
    let project = Project::new("odd", &[]);
    project.environment(&[PYTEST]);
    let good = test(&[], "test_a");
    for file in [
        "-p/test_a.py",
        "a b/test_a.py",
        "@a.py",
        "a::b.py",
        "a[1].py",
    ] {
        assert_eq!(
            project.shown(file, Which::One(&good)),
            Err(Not::Unclear),
            "{file}"
        );
    }
    for name in ["", "a b", "a::b", "-k", "a[1]"] {
        let odd = test(&[], name);
        assert_eq!(
            project.shown("a.py", Which::One(&odd)),
            Err(Not::Unclear),
            "{name}"
        );
    }
    let outside = command(
        &project.0,
        &project.0,
        Path::new("/else/test_a.py"),
        Which::One(&good),
        &[],
    );
    assert_eq!(outside, Err(Not::Unclear));
}
