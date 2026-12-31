//! Tests of the command that runs a Swift package's tests (ADR 0361, step 7).
//!
//! Must not depend on: a Swift installed, or a process.

use std::fs;
use std::path::PathBuf;

use oso_core::editor::NamedTest;
use regex::Regex;

use super::super::program::Program;
use super::super::results::TestTool;
use super::{Not, Which, command};

struct Project(PathBuf);

impl Project {
    fn new(name: &str) -> Self {
        let base = std::env::temp_dir().canonicalize().unwrap();
        let project = Self(base.join(format!("oso-swift-command-{name}-{}", std::process::id())));
        let _ = fs::remove_dir_all(&project.0);
        project.write("p/a/Package.swift");
        project
    }

    fn write(&self, path: &str) -> PathBuf {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "").unwrap();
        path
    }

    /// The words of the command for `which` of `file`, which runs in `a`.
    fn words(&self, file: &str, which: Which<'_>) -> Result<Vec<String>, Not> {
        let root = self.0.join("p");
        let (found, tool) = command(&root, &root, &root.join(file), which)?;
        let at = root.join("a");
        assert_eq!(found.program, Program::Named("swift"));
        let of = TestTool::Swift {
            at: at.display().to_string(),
        };
        assert_eq!((found.directory, tool), (at, of));
        Ok(found.words)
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

const FILE: &str = "a/Tests/My-Tests/deep/ATests.swift";

/// Which of `names` the last word, a pattern, matches.
fn matched<'a>(words: &[String], names: &[&'a str]) -> Vec<&'a str> {
    let pattern = Regex::new(words.last().unwrap()).unwrap();
    (names.iter().copied())
        .filter(|name| pattern.is_match(name))
        .collect()
}

/// The names as `swift test list` and the library's own identifiers have them.
#[test]
fn a_test_is_asked_for_by_its_whole_name_in_either_library() {
    let project = Project::new("one");
    let one = |modules: &[&str], name| project.words(FILE, Which::One(&test(modules, name)));
    let words = one(&["ATests"], "adds").unwrap();
    assert_eq!(words, ["test", "--filter", r"^My_Tests\.ATests/adds(\(|$)"]);
    let names = [
        "My_Tests.ATests/adds",
        "My_Tests.ATests/adds()",
        "My_Tests.ATests/adds()/ATests.swift:3:4",
        "My_Tests.ATests/adds(_:)/ATests.swift:5:4",
        "My_Tests.ATests/addsBadly",
        "My_Tests.ATests/addsBadly()",
        "My_Tests.ATests/Inner/adds()",
        "My_Tests.BATests/adds",
        "Other_My_Tests.ATests/adds",
    ];
    assert_eq!(matched(&words, &names), names[..4]);
    let words = one(&["ATests", "Inner"], "adds").unwrap();
    assert_eq!(matched(&words, &names), names[6..7]);
    let words = one(&[], "free").unwrap();
    assert_eq!(words[2], r"^My_Tests\.free(\(|$)");
}

/// What stands in the pattern is a name of letters, digits and `_` alone, so nothing in it has a meaning there.
#[test]
fn each_kind_of_name_gives_its_pattern_or_none() {
    let project = Project::new("kinds");
    let one = |modules: &[&str], name| match project.words(FILE, Which::One(&test(modules, name))) {
        Ok(words) => words[2].clone(),
        Err(Not::Said(why)) => why,
        Err(other) => panic!("{other:?}"),
    };
    // `@Test("adds, well (1)") func titled()` goes by its function's name, as the library has it.
    assert_eq!(one(&["A"], "titled"), r"^My_Tests\.A/titled(\(|$)");
    // `@Suite struct A { @Suite struct Inner { … } }`, and an extension of `A.Inner`.
    let nested = one(&["A", "Inner", "Deep"], "adds");
    assert_eq!(nested, r"^My_Tests\.A/Inner/Deep/adds(\(|$)");
    assert_eq!(one(&["Größe"], "zählt"), r"^My_Tests\.Größe/zählt(\(|$)");
    for (modules, name) in [
        (&["A"][..], "`adds (1) or more`"),
        (&["A"], "`default`"),
        (&["`A.*`"], "adds"),
        (&["A"], "adds|sums"),
        (&["A"], ".*"),
    ] {
        assert!(one(modules, name).starts_with("a name in backquotes"));
    }
    // A file with one runs the types beside it too, as the whole target does.
    let raw = [test(&["A"], "adds"), test(&["`A.*`"], "adds")];
    let words = project.words(FILE, Which::File(&raw)).unwrap();
    assert_eq!(words[2], r"^My_Tests\.");
}

#[test]
fn a_file_s_types_run_whole_and_too_many_run_the_target() {
    let project = Project::new("file");
    let tests = [
        test(&["ATests"], "adds"),
        test(&["ATests", "Inner"], "deep"),
        test(&[], "free"),
    ];
    let words = project.words(FILE, Which::File(&tests)).unwrap();
    assert_eq!(words[2], r"^My_Tests\.(ATests/|free\()");
    let names = [
        "My_Tests.ATests/inherited",
        "My_Tests.free()/ATests.swift:1:1",
        "My_Tests.freely()",
        "My_Tests.ATestsMore/adds",
    ];
    assert_eq!(matched(&words, &names), names[..2]);
    let many: Vec<_> = (0..201).map(|n| test(&[], &format!("t{n}"))).collect();
    for tests in [&many[..], &[test(&[], "`a raw name`")]] {
        let words = project.words(FILE, Which::File(tests)).unwrap();
        assert_eq!(words[2], r"^My_Tests\.");
    }
    assert_eq!(project.words(FILE, Which::File(&[])), Err(Not::Tests));
}

#[test]
fn all_of_them_need_no_name_and_what_tells_no_target_runs_nothing() {
    let project = Project::new("all");
    let adds = test(&["ATests"], "adds");
    for file in [FILE, "a/README.md", "a/Sources/A/a.swift"] {
        assert_eq!(project.words(file, Which::All).unwrap(), ["test"]);
    }
    let said = |file, test: &NamedTest| match project.words(file, Which::One(test)) {
        Err(Not::Said(why)) => why,
        other => panic!("{other:?}"),
    };
    for file in ["a/Sources/A/a.swift", "a/Tests/a.swift", "a/More/T/a.swift"] {
        assert!(said(file, &adds).starts_with("this file is not in Tests/TARGET/"));
    }
    assert!(said(FILE, &test(&["ATests"], "`a raw name`")).starts_with("a name in backquotes"));
    for name in ["a|b", "a.*", "-a", "", "a(b"] {
        assert!(!said(FILE, &test(&["ATests"], name)).is_empty());
    }
    let odd = project.words("a/Tests/T (1)/a.swift", Which::One(&adds));
    assert_eq!(odd, Err(Not::Unclear));
    // No manifest between the file and the root, nor one that a link leads out for.
    assert_eq!(
        project.words("b/Tests/T/a.swift", Which::All),
        Err(Not::Package)
    );
    let outside = project.write("Package.swift");
    fs::create_dir_all(project.0.join("p/c")).unwrap();
    std::os::unix::fs::symlink(outside, project.0.join("p/c/Package.swift")).unwrap();
    assert_eq!(
        project.words("c/Tests/T/a.swift", Which::All),
        Err(Not::Package)
    );
}

/// Its scheme and its device are nowhere that oso reads, so the person's own command is what runs.
#[test]
fn an_xcode_project_with_no_command_says_where_it_goes() {
    let project = Project::new("xcode");
    let file = project.write("p/app/Tests/ATests.swift");
    let root = project.0.join("p");
    let asked = || command(&root, &root, &file, Which::All);
    assert!(matches!(asked(), Err(Not::Package)));
    project.write("p/app/Shop.xcodeproj/project.pbxproj");
    let why = asked().unwrap_err();
    assert!(
        matches!(&why, Not::Said(why) if why.contains("[run.projects]")),
        "{why:?}"
    );
    // A package in the same place has its own.
    project.write("p/app/Package.swift");
    assert!(asked().is_ok());
}
