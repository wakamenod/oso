//! Tests of which test runs, and of the row that its command is (ADR 0361), in directories of their
//! own.
//!
//! Must not depend on: a tool; nothing is run.

use std::collections::HashMap;
use std::path::Path;

use oso_core::buffer::Mode;
use oso_core::editor::NamedTest;
use oso_core::rope::Rope;

use super::super::cmake;
use super::super::offered::Row;
use super::super::program::Program;
use super::super::results::TestTool;
use super::super::test_command::{Not, TestCommand};
use super::{Testing, Wanted, agreed, asked_from, at_point, found, listed, past_indentation, why};
use crate::config::{Flutter, OwnCommand, Part, RunSettings};

fn test(name: &str, range: std::ops::Range<usize>) -> NamedTest {
    NamedTest {
        name: name.into(),
        modules: Vec::new(),
        range,
        call: false,
        arguments: None,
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
fn the_cursor_before_a_literate_line_s_text_is_on_it_too() {
    let text = Rope::from("a\n>  it b\n");
    let at = |mode| [2, 3, 5].map(|cursor| past_indentation(&text, mode, cursor));
    assert_eq!(at(Mode::LiterateHaskell), [5; 3]);
    assert_eq!(at(Mode::Haskell)[0], 2);
}

#[test]
fn the_cursor_before_a_line_s_text_is_on_what_the_line_has() {
    let text = Rope::from("a\n \t it b\n  \n");
    let at = |cursor| past_indentation(&text, Mode::Haskell, cursor);
    assert_eq!([at(0), at(1)], [0, 1]);
    assert_eq!([at(2), at(4), at(5)], [5; 3]);
    // Past the first letter, blanks are the text's own.
    assert_eq!([at(7), at(8)], [7, 8]);
    assert_eq!([at(10), at(12), at(13)], [12, 12, 13]);
}

#[test]
fn a_window_of_the_runs_asks_from_where_the_last_command_ran() {
    let from = |directory: &str, last: Option<&str>| {
        asked_from(
            Path::new("/w/shop"),
            Path::new(directory),
            last.map(Path::new),
        )
    };
    assert_eq!(from("/w/shop/a", Some("/w/shop/b")), Path::new("/w/shop/a"));
    assert_eq!(from("/", Some("/w/shop/b")), Path::new("/w/shop/b"));
    assert_eq!(from("/w/shopping", Some("/w")), Path::new("/w/shop"));
    assert_eq!(from("/", None), Path::new("/w/shop"));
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

    /// The one command there is.
    fn row(&self, file: &str, wanted: &Wanted) -> Result<Row, Not> {
        let mut rows = self.rows(file, wanted, &HashMap::new())?;
        assert_eq!(rows.len(), 1);
        Ok(rows.remove(0))
    }

    fn rows(
        &self,
        file: &str,
        wanted: &Wanted,
        picked: &HashMap<String, String>,
    ) -> Result<Vec<Row>, Not> {
        found(
            &self.0,
            (&self.0.join(file), Mode::Fundamental),
            wanted,
            (&RunSettings::default(), &Flutter::default(), &[], picked),
        )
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
    let one = Wanted::One(test("adds", 0..1), 1, None);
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
    let one = Wanted::One(test("adds", 0..1), 1, None);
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
    // A file's command is taken as it is, not as its tool.
    let mut other = plain.clone();
    other.text.push_str(" more");
    assert!(testing.took(here, std::slice::from_ref(&plain)));
    assert!(!testing.took(there, std::slice::from_ref(&plain)));
    assert!(!testing.took(here, &[other]));
    assert!(!testing.took(here, std::slice::from_ref(&row)));
    testing.ran(here, &row);
    assert!(testing.agreed.contains(&agreed(here, &row)));
    assert!(testing.took(here, std::slice::from_ref(&row)));
    assert!(!testing.agreed.contains(&agreed(there, &row)));
    assert_eq!(testing.last.get(here), Some(&row));
}

/// The person's own command shows again once `[run]` has another, though its program is the same.
#[test]
fn a_command_of_the_person_s_is_agreed_to_as_it_is_written() {
    let own = |word: &str| {
        let own = OwnCommand {
            program: "just".into(),
            words: vec![vec![Part::Text(word.into())]],
        };
        Row::of_own(own, vec![word.into()], None)
    };
    let (mut testing, here) = (Testing::default(), Path::new("/w"));
    testing.ran(here, &own("test"));
    assert!(testing.agreed.contains(&agreed(here, &own("test"))));
    assert!(!testing.agreed.contains(&agreed(here, &own("deploy"))));
    assert_eq!(testing.last.get(here), Some(&own("test")));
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
        "a_test.dart",
        "a.swift",
        "a.hs",
        "a.md",
    ] {
        for unnamed in [test("", 0..1), around.clone()] {
            let runs = !file.ends_with(".md");
            let not = if runs { Not::Unnamed } else { Not::Language };
            let row = project.row(file, &Wanted::One(unnamed, 1, None));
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
    let row = project
        .row("a/t/test_a.py", &Wanted::One(one, 1, None))
        .unwrap();
    let words = "-m unittest -v t.test_a.Adds.test_in";
    assert_eq!(row.text, format!("cd a && ../.venv/bin/python {words}"));
    assert_eq!(
        (&*row.file, &row.tests),
        ("unittest", &Some(TestTool::Unittest))
    );
    let all = project.row("a/notes.md", &Wanted::All).unwrap();
    assert_eq!(all.text, "cd a && ../.venv/bin/python -m unittest -v");
}

#[test]
fn a_swift_row_says_its_pattern_quoted_and_its_test_as_a_person_would() {
    let files = [("a/Package.swift", ""), ("a/Tests/T/a.swift", "")];
    let project = Project::new("swift", &files);
    let mut one = test("adds", 0..1);
    one.modules = vec!["A".into()];
    let row = project
        .row("a/Tests/T/a.swift", &Wanted::One(one, 1, None))
        .unwrap();
    let shown = r"cd a && swift test --filter '^T\.A/adds(\(|$)'";
    assert_eq!(
        (row.text.as_str(), row.one.as_deref()),
        (shown, Some("A/adds"))
    );
    assert_eq!(row.file, "Package.swift, may get packages");
    // From a file of no language's too.
    let all = project.row("a/notes.md", &Wanted::All).unwrap();
    assert_eq!(all.text, "cd a && swift test");
}

/// The first time the person sees which Gradle runs, what it may download, and oso's own script.
#[test]
fn a_gradle_row_says_all_that_runs_and_what_it_may_get() {
    let files = [
        ("settings.gradle.kts", ""),
        ("a/build.gradle", ""),
        ("a/src/test/java/p/OneTest.java", "package p;\n"),
    ];
    let project = Project::new("gradle", &files);
    let mut one = test("adds", 0..1);
    one.modules = vec!["OneTest".into(), "Inner".into()];
    let asked = |project: &Project| {
        let one = Wanted::One(one.clone(), 1, None);
        project.row("a/src/test/java/p/OneTest.java", &one).unwrap()
    };
    let own = "'-Dorg.gradle.daemon.idletimeout=600000' --init-script /oso-state/runs/oso.gradle";
    let row = asked(&project);
    assert_eq!(
        row.text,
        format!("cd a && gradle test --rerun --tests 'p.OneTest$Inner.adds' {own}")
    );
    assert_eq!(row.one.as_deref(), Some("OneTest.Inner.adds"));
    assert_eq!(row.file, "Gradle's build files, may get packages");
    std::fs::write(project.0.join("gradlew"), "").unwrap();
    let row = asked(&project);
    assert_eq!(
        row.text,
        format!("cd a && ../gradlew test --rerun --tests 'p.OneTest$Inner.adds' {own}")
    );
    assert!(row.file.contains("may download Gradle"), "{}", row.file);
    // All of them run from the top, asked for from any file.
    let all = project.row("a/notes.md", &Wanted::All).unwrap();
    assert_eq!(all.text, format!("./gradlew test --rerun --continue {own}"));
}

#[test]
fn a_maven_row_says_its_part_and_the_nearest_build_counts() {
    let files = [
        ("pom.xml", "<module>a</module>"),
        ("a/pom.xml", ""),
        ("a/src/test/java/OneTest.java", ""),
        ("b/build.gradle", ""),
    ];
    let project = Project::new("maven", &files);
    let mut one = test("adds", 0..1);
    one.modules = vec!["OneTest".into()];
    let one = Wanted::One(one, 1, None);
    let row = project.row("a/src/test/java/OneTest.java", &one).unwrap();
    let rest = "-pl a -am '-Dsurefire.failIfNoSpecifiedTests=false'";
    assert_eq!(
        row.text,
        format!("mvn -B test '-Dtest=OneTest#adds' {rest}")
    );
    assert_eq!(row.one.as_deref(), Some("OneTest.adds"));
    assert_eq!(row.file, "pom.xml, may get packages");
    std::fs::write(project.0.join("mvnw"), "").unwrap();
    let all = project.row("a/notes.md", &Wanted::All).unwrap();
    assert_eq!(all.text, "./mvnw -B test --fail-at-end");
    assert!(all.file.contains("may download Maven"), "{}", all.file);
    // Gradle's build is nearer there, and goes first where both are.
    let gradle = |file: &str| project.row(file, &Wanted::All).unwrap().tests;
    assert_eq!(gradle("b/notes.md"), Some(TestTool::Gradle));
    std::fs::write(project.0.join("build.gradle"), "").unwrap();
    assert_eq!(gradle("notes.md"), Some(TestTool::Gradle));
    assert_eq!(gradle("a/notes.md"), Some(TestTool::Maven));
}

/// The row says both programs, and a C file's own tests are not known.
#[test]
fn a_row_of_cmake_s_says_the_build_and_the_tests_after_it() {
    let project = Project::new("cmake", &[("a/CMakeLists.txt", ""), ("a/src/x.c", "")]);
    let home = project.0.join("a");
    let cache = format!(
        "CMAKE_CACHEFILE_DIR:INTERNAL={0}/build\nCMAKE_GENERATOR:INTERNAL=Ninja\nCMAKE_HOME_DIRECTORY:INTERNAL={0}\n",
        home.display()
    );
    std::fs::create_dir(home.join("build")).unwrap();
    std::fs::write(home.join("build/CMakeCache.txt"), cache).unwrap();
    let shown = "cd a && cmake --build build && ctest --test-dir build --output-on-failure";
    for file in ["a/src/x.c", "a/CMakeLists.txt"] {
        let row = project.row(file, &Wanted::All).unwrap();
        assert_eq!(row.text, shown);
        assert_eq!(row.file, "CMakeLists.txt, may get packages");
        assert_eq!(row.then.map(|step| step.program), Some("ctest"));
    }
    let of_file = found(
        &project.0,
        (&home.join("src/x.c"), Mode::C),
        &Wanted::File(Vec::new()),
        (
            &RunSettings::default(),
            &Flutter::default(),
            &[],
            &HashMap::new(),
        ),
    );
    assert!(why(of_file.unwrap_err()).contains("C-c c a runs all"));

    // With another build beside it there is a row for each, with its kind, and the one that was taken goes first.
    let cache = |kind: &str, build: &str| {
        let text = format!(
            "CMAKE_BUILD_TYPE:STRING={kind}\nCMAKE_CACHEFILE_DIR:INTERNAL={0}/{build}\n\
             CMAKE_GENERATOR:INTERNAL=Ninja\nCMAKE_HOME_DIRECTORY:INTERNAL={0}\n",
            home.display()
        );
        std::fs::create_dir_all(home.join(build)).unwrap();
        std::fs::write(home.join(build).join("CMakeCache.txt"), text).unwrap();
    };
    cache("Release", "out/build/fast");
    let rows = |picked: &HashMap<String, String>| {
        let rows = project.rows("a/src/x.c", &Wanted::All, picked).unwrap();
        (rows.into_iter())
            .map(|row| (row.text, row.file.into_owned()))
            .collect::<Vec<_>>()
    };
    let plain = (shown.to_owned(), "no kind, may get packages".to_owned());
    let fast = (
        "cd a && cmake --build out/build/fast && ctest --test-dir out/build/fast --output-on-failure"
            .to_owned(),
        "Release, may get packages".to_owned(),
    );
    assert_eq!(rows(&HashMap::new()), [plain.clone(), fast.clone()]);
    let taken = HashMap::from([("a".to_owned(), "out/build/fast".to_owned())]);
    assert_eq!(rows(&taken), [fast, plain]);
    // Whichever is selected, its build and its kind are read.
    for row in project.rows("a/src/x.c", &Wanted::All, &taken).unwrap() {
        is_drawn_whole(&row);
    }
}

/// Taking a row of the prompt takes its build, and an answer that is none of its rows takes none.
#[test]
fn the_row_that_answers_the_prompt_is_the_build_from_then_on() {
    let row = |build: &str| {
        let command = TestCommand {
            program: Program::Named("cmake"),
            words: cmake::words(build),
            directory: "/w".into(),
        };
        let row = Row::of_tests(Path::new("/w"), command, TestTool::Ctest).unwrap();
        row.followed_by(cmake::tests_in(build))
    };
    let rows = [row("debug"), row("release")];
    let mut testing = Testing::default();
    let mut answer = |text: &str| {
        let taken = testing.take(Path::new("/w"), rows.to_vec(), text);
        (taken, testing.builds.of_root(Path::new("/w")))
    };
    assert_eq!(answer("cmake --build other"), (None, HashMap::new()));
    let picked = HashMap::from([(String::new(), "release".to_owned())]);
    assert_eq!(answer(&rows[1].text), (Some(rows[1].clone()), picked));
}

#[test]
fn a_haskell_row_says_its_suite_and_its_test_as_a_person_would() {
    let package = "name: app\ntest-suite spec\n  build-depends: hspec\n";
    let project = Project::new("haskell", &[("a/app.cabal", package)]);
    let mut one = test("adds two", 0..1);
    (one.modules, one.call) = (vec!["add".into()], true);
    let row = project
        .row("a/ASpec.hs", &Wanted::One(one, 1, None))
        .unwrap();
    let shown = "cd a && cabal test '--test-show-details=direct' app:test:spec '--test-option=--match' \
                 '--test-option=/add/adds two/'";
    assert_eq!(
        (row.text.as_str(), row.one.as_deref()),
        (shown, Some("add adds two"))
    );
    assert_eq!(row.file, ".cabal, may get packages");
    // From a file of no language's too.
    let all = project.row("a/notes.md", &Wanted::All).unwrap();
    assert!(all.text.starts_with("cd a && cabal test --keep-going "));
}

#[track_caller]
fn is_drawn_whole(row: &Row) {
    crate::app::draw::float::is_drawn_whole(
        &listed(std::slice::from_ref(row)),
        (&row.text, &row.file),
    );
}

#[test]
fn the_first_prompt_draws_the_whole_command_and_what_is_said_of_it() {
    let at = || "a".to_owned();
    let tools = [
        TestTool::Cargo,
        TestTool::Go {
            at: at(),
            module: at(),
        },
        TestTool::Unittest,
        TestTool::Pytest,
        TestTool::Rspec,
        TestTool::Minitest,
        TestTool::Node { file: None },
        TestTool::Vitest { one: true },
        TestTool::Jest,
        TestTool::Dart { at: at() },
        TestTool::Swift { at: at() },
        TestTool::Ctest,
        TestTool::Haskell {
            stack: true,
            packages: Vec::new(),
        },
        TestTool::Haskell {
            stack: false,
            packages: Vec::new(),
        },
        TestTool::Gradle,
        TestTool::Maven,
    ];
    let path = format!("/Users/me/{}/oso.gradle", "long-name/".repeat(9));
    let long = [
        "test",
        "--rerun",
        "--name=^outer adds(?: a)?$",
        "--init-script",
        &path,
    ];
    for tool in tools {
        for words in [&long[..], &long[..1]] {
            let command = TestCommand {
                program: Program::Named("cargo"),
                words: words.iter().map(|word| (*word).to_owned()).collect(),
                directory: "/w/shop".into(),
            };
            let row = Row::of_tests(Path::new("/w/shop"), command, tool.clone()).unwrap();
            is_drawn_whole(&row);
        }
    }
    // What the script of a project says is longer.
    let files = [("build.gradle", ""), ("gradlew", "")];
    let project = Project::new("drawn", &files);
    let all = project.row("notes.md", &Wanted::All).unwrap();
    assert!(all.file.contains("may download Gradle"), "{}", all.file);
    is_drawn_whole(&all);
    let files = [
        ("pom.xml", "<module>a</module>"),
        ("mvnw", ""),
        ("a/pom.xml", ""),
        ("a/src/test/java/OneTest.java", ""),
    ];
    let project = Project::new("drawn-maven", &files);
    let mut one = test("adds", 0..1);
    one.modules = vec!["OneTest".into()];
    for wanted in [Wanted::All, Wanted::One(one, 1, None)] {
        let row = project.row("a/src/test/java/OneTest.java", &wanted);
        let row = row.unwrap();
        assert!(row.file.contains("may download Maven"), "{}", row.file);
        is_drawn_whole(&row);
    }
}
