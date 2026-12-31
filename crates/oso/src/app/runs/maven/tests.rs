//! Tests of the command that runs a Maven project's tests (ADR 0361, step 7e).
//!
//! Must not depend on: a Maven or a Java installed, or a process.

use std::fs;
use std::path::PathBuf;

use oso_core::editor::NamedTest;

use super::super::program::Program;
use super::super::results::TestTool;
use super::{Not, OTHERS, Which, command};

struct Project(PathBuf);

impl Project {
    /// A build whose top names `libs/a`, which names `b` below it.
    fn new(name: &str) -> Self {
        let base = std::env::temp_dir().canonicalize().unwrap();
        let project = Self(base.join(format!("oso-maven-command-{name}-{}", std::process::id())));
        let _ = fs::remove_dir_all(&project.0);
        project.write(
            "p/pom.xml",
            "<modules>\n<module>x</module><module> ./libs/a/ </module></modules>",
        );
        project.write("p/libs/a/pom.xml", "<module>b/pom.xml</module>");
        project.write("p/libs/a/b/pom.xml", "<project/>");
        for file in [IN_TOP, IN_A, IN_B] {
            project.write(file, "package p.q;\n");
        }
        project
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
    }

    /// The directory below the root, and the words after `-B test`, for `which` of `file`.
    fn words(&self, file: &str, which: Which<'_>) -> Result<(String, Vec<String>), Not> {
        let root = self.0.join("p");
        let (found, tool) = command(&root, &root, &self.0.join(file), which)?;
        assert_eq!(
            (found.program, tool),
            (Program::Named("mvn"), TestTool::Maven)
        );
        let words = found.words.strip_prefix(&["-B", "test"].map(str::to_owned));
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

const IN_TOP: &str = "p/src/test/java/p/q/OneTest.java";
const IN_A: &str = "p/libs/a/src/test/java/p/q/OneTest.java";
const IN_B: &str = "p/libs/a/b/src/test/java/p/q/OneTest.java";

#[test]
fn a_test_runs_by_its_whole_name_from_the_top_of_its_build() {
    let project = Project::new("one");
    let adds = test(&["OneTest"], "adds");
    let (directory, words) = project.words(IN_TOP, Which::One(&adds)).unwrap();
    assert_eq!(
        (directory.as_str(), words),
        ("", vec!["-Dtest=p.q.OneTest#adds".into()])
    );
    let deep = test(&["OneTest", "Inner"], "deep");
    for (file, part) in [(IN_A, "libs/a"), (IN_B, "libs/a/b")] {
        let (directory, words) = project.words(file, Which::One(&deep)).unwrap();
        assert_eq!(directory, "");
        assert_eq!(
            words,
            ["-Dtest=p.q.OneTest$Inner#deep", "-pl", part, "-am", OTHERS]
        );
    }
}

#[test]
fn a_part_that_no_other_names_is_a_build_of_its_own() {
    let project = Project::new("alone");
    project.write("p/pom.xml", "<modules><module>libs/ab</module></modules>");
    let adds = test(&["OneTest"], "adds");
    let (directory, words) = project.words(IN_B, Which::One(&adds)).unwrap();
    assert_eq!(directory, "libs/a");
    assert_eq!(words[1..], ["-pl", "b", "-am", OTHERS]);
}

#[test]
fn a_file_runs_by_its_classes_and_all_of_them_from_the_top() {
    let project = Project::new("file");
    let tests = [
        test(&["OneTest"], "adds"),
        test(&["OneTest", "Inner"], "deep"),
        test(&["B"], "x"),
    ];
    let (_, words) = project.words(IN_TOP, Which::File(&tests)).unwrap();
    assert_eq!(words, ["-Dtest=p.q.OneTest,p.q.B"]);
    let (directory, words) = project.words(IN_B, Which::All).unwrap();
    assert_eq!(
        (directory.as_str(), words),
        ("", vec!["--fail-at-end".into()])
    );
    let many: Vec<_> = (0..201).map(|n| test(&[&format!("C{n}")], "x")).collect();
    let (_, words) = project.words(IN_A, Which::File(&many)).unwrap();
    assert_eq!(words, ["-pl", "libs/a", "-am", OTHERS]);
    assert_eq!(project.words(IN_A, Which::File(&[])), Err(Not::Tests));
}

/// Maven 3.10.3 ran one of Kotlin's so, and that one alone.
#[test]
fn a_name_with_blanks_within_it_is_one_word() {
    let project = Project::new("blanks");
    for name in ["adds two numbers", "adds 2  numbers"] {
        let one = test(&["OneTest"], name);
        let (_, words) = project.words(IN_TOP, Which::One(&one)).unwrap();
        assert_eq!(words, [format!("-Dtest=p.q.OneTest#{name}")]);
    }
}

/// Maven reads signs in the word for a test, and in that for a part.
#[test]
fn a_name_that_maven_would_read_as_another_runs_nothing() {
    let project = Project::new("not");
    for name in [
        "",
        " ",
        "a*",
        "a+b",
        "a,b",
        "a#b",
        "a\nb",
        "!a",
        "[1]",
        " adds",
        "adds ",
        "a\tb",
        "a\u{a0}b",
        "a\u{3000}b",
        "adds two, three",
        "adds %one",
        "a two+b",
        "2 and 2",
    ] {
        let one = test(&["OneTest"], name);
        assert!(
            project
                .why(IN_TOP, Which::One(&one))
                .contains("signs that Maven reads"),
            "{name}"
        );
    }
    let adds = test(&["OneTest"], "adds");
    let strange = test(&["a class"], "adds");
    assert!(
        project
            .why(IN_TOP, Which::One(&strange))
            .contains("in backquotes")
    );
    project.write("p/OneTest.java", "package p.q;\n");
    assert!(
        project
            .why("p/OneTest.java", Which::One(&adds))
            .contains("not in src/test/")
    );
    for part in ["-am", "!x", "a,b", "a b", "?x"] {
        project.write("p/pom.xml", &format!("<module>{part}</module>"));
        project.write(&format!("p/{part}/pom.xml"), "");
        let file = format!("p/{part}/src/test/java/p/q/OneTest.java");
        project.write(&file, "package p.q;\n");
        assert_eq!(
            project.words(&file, Which::One(&adds)),
            Err(Not::Unclear),
            "{part}"
        );
    }
    assert_eq!(project.words("other/A.java", Which::All), Err(Not::Package));
}
