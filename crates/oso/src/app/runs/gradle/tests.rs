//! Tests of the command that runs a Gradle project's tests (ADR 0361, step 7d).
//!
//! Must not depend on: a Gradle or a Java installed, or a process.

use std::fs;
use std::path::PathBuf;

use oso_core::editor::NamedTest;

use super::super::program::Program;
use super::super::results::TestTool;
use super::{IDLE, Not, Which, command};

struct Project(PathBuf);

impl Project {
    fn new(name: &str) -> Self {
        let base = std::env::temp_dir().canonicalize().unwrap();
        let project = Self(base.join(format!("oso-gradle-command-{name}-{}", std::process::id())));
        let _ = fs::remove_dir_all(&project.0);
        project.write("p/settings.gradle", "");
        project.write("p/a/build.gradle.kts", "");
        project.write(FILE, "package p.q;\n");
        project
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
    }

    /// The directory below the root, and the words between `test --rerun` and oso's own, for `which` of `file`.
    fn words(&self, file: &str, which: Which<'_>) -> Result<(String, Vec<String>), Not> {
        let root = self.0.join("p");
        let (found, tool) = command(&root, &root, &self.0.join(file), which)?;
        assert_eq!(
            (found.program, tool),
            (Program::Named("gradle"), TestTool::Gradle)
        );
        let own = ["--init-script", "/oso-state/runs/oso.gradle"];
        let words = found
            .words
            .strip_prefix(&["test", "--rerun"].map(str::to_owned));
        let words = words
            .unwrap()
            .strip_suffix(&[IDLE, own[0], own[1]].map(str::to_owned));
        let below = found.directory.strip_prefix(&root).unwrap();
        Ok((below.display().to_string(), words.unwrap().to_vec()))
    }

    fn why(&self, file: &str, which: Which<'_>) -> String {
        match self.words(file, which) {
            Err(Not::Said(why)) => why,
            other => panic!("{other:?}"),
        }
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
        modules: modules.iter().map(|of| (*of).to_owned()).collect(),
        range: 0..1,
        call: false,
        arguments: None,
    }
}

const FILE: &str = "p/a/src/test/java/p/q/OneTest.java";

#[test]
fn a_test_runs_by_its_whole_name_in_the_part_that_has_it() {
    let project = Project::new("one");
    for (modules, name, asked) in [
        (&["OneTest"][..], "adds", "p.q.OneTest.adds"),
        (&["OneTest", "Inner"], "deep", "p.q.OneTest$Inner.deep"),
        (&["OneTest"], "adds two; --x", "p.q.OneTest.adds two; --x"),
    ] {
        let one = test(modules, name);
        let (directory, words) = project.words(FILE, Which::One(&one)).unwrap();
        assert_eq!(
            (directory.as_str(), words),
            ("a", vec!["--tests".into(), asked.into()])
        );
    }
}

#[test]
fn a_file_runs_by_its_classes_and_all_of_them_from_the_top() {
    let project = Project::new("file");
    let tests = [
        test(&["OneTest"], "adds"),
        test(&["OneTest", "Inner"], "deep"),
        test(&["B"], "x"),
    ];
    let (directory, words) = project.words(FILE, Which::File(&tests)).unwrap();
    assert_eq!(directory, "a");
    assert_eq!(words, ["--tests", "p.q.OneTest", "--tests", "p.q.B"]);
    let (directory, words) = project.words(FILE, Which::All).unwrap();
    assert_eq!((directory.as_str(), words), ("", vec!["--continue".into()]));
    // A file with very many classes runs its part.
    let many: Vec<_> = (0..201).map(|n| test(&[&format!("C{n}")], "x")).collect();
    let (directory, words) = project.words(FILE, Which::File(&many)).unwrap();
    assert_eq!((directory.as_str(), words.len()), ("a", 0));
    assert_eq!(project.words(FILE, Which::File(&[])), Err(Not::Tests));
}

/// An empty or a wrong name would run other tests than the one asked for, or say that none is there.
#[test]
fn what_gradle_could_not_find_or_would_read_as_more_runs_nothing() {
    let project = Project::new("not");
    let adds = test(&["OneTest"], "adds");
    for name in ["", "a*", "a\nb"] {
        let one = test(&["OneTest"], name);
        assert!(
            project
                .why(FILE, Which::One(&one))
                .contains("a sign that Gradle reads")
        );
    }
    let strange = test(&["a class"], "adds");
    assert!(
        project
            .why(FILE, Which::One(&strange))
            .contains("in backquotes")
    );
    assert!(
        project
            .why(FILE, Which::File(&[strange]))
            .contains("in backquotes")
    );
    for other in [
        "p/a/src/it/java/p/q/OneTest.java",
        "p/a/test/OneTest.java",
        "p/a/OneTest.java",
    ] {
        project.write(other, "package p.q;\n");
        assert!(
            project
                .why(other, Which::One(&adds))
                .contains("not in src/test/"),
            "{other}"
        );
    }
    project.write(FILE, "/* package p.q;\n");
    assert!(
        project
            .why(FILE, Which::One(&adds))
            .contains("package is not clear")
    );
}

#[test]
fn a_file_with_no_build_of_gradle_s_above_it_has_no_command() {
    let project = Project::new("none");
    for build in ["p/settings.gradle", "p/a/build.gradle.kts"] {
        fs::remove_file(project.0.join(build)).unwrap();
    }
    // One above the root is none of the project's, nor is a link out of it.
    project.write("build.gradle", "");
    std::os::unix::fs::symlink(
        project.0.join("build.gradle"),
        project.0.join("p/build.gradle"),
    )
    .unwrap();
    assert_eq!(project.words(FILE, Which::All), Err(Not::Package));
}
