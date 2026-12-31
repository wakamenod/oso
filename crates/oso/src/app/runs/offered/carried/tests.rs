//! Tests of rows that a restart hands over (ADR 0361, step 8c).
//!
//! Must not depend on: files or processes.

use std::path::Path;

use super::{Row, agreed_carried, agreed_to_carry, tool, tool_words};
use crate::app::runs::cmake;
use crate::app::runs::offered::{BUILDS, LOCKS};
use crate::app::runs::program::Program;
use crate::app::runs::results::TestTool;
use crate::app::runs::test_command::TestCommand;
use crate::carry::runs::{CarriedKind, CarriedRow};
use crate::config::{OwnCommand, Part};

fn strings(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

fn own() -> OwnCommand {
    let text = |text: &str| Part::Text(text.to_owned());
    OwnCommand {
        program: "/opt/runner".to_owned(),
        // `=`, `file` and `test` as text stay text.
        words: vec![
            vec![text("--only="), Part::Test],
            vec![Part::File],
            vec![text("file")],
            vec![text("=test")],
            vec![text("")],
        ],
    }
}

fn of_tests(program: &'static str, below: &str, tests: TestTool) -> Row {
    let command = TestCommand {
        program: Program::Named(program),
        words: strings(&["test", "a b"]),
        directory: Path::new("/w").join(below),
    };
    Row::of_tests(Path::new("/w"), command, tests).unwrap()
}

/// CMake's row that makes `makes` and runs the tests of `tests`.
fn of_cmake(below: &str, makes: &str, tests: &str) -> Row {
    let command = TestCommand {
        program: Program::Named("cmake"),
        words: cmake::words(makes),
        directory: Path::new("/w").join(below),
    };
    let row = Row::of_tests(Path::new("/w"), command, TestTool::Ctest).unwrap();
    row.followed_by(cmake::tests_in(tests))
}

/// `row` handed over and read back.
fn over(row: &Row) -> Option<Row> {
    let command = row.to_carry()?;
    let CarriedKind::Row(row) = command.kind else {
        panic!("a row is handed over as one");
    };
    Row::carried(command.text, *row)
}

#[test]
fn every_kind_of_row_comes_back_as_it_was() {
    let mut one = of_tests("cargo", "crates/a", TestTool::Cargo);
    one.one = Some("adds".to_owned());
    let rows = [
        one,
        of_cmake("", "build", "build"),
        of_cmake("a", "out/build/debug", "out/build/debug"),
        Row::of_own(own(), strings(&["--only=adds"]), Some(TestTool::Pytest)),
        Row::of_own(own(), Vec::new(), None),
        Row::of_build("a dir", &strings(&["build"]), "TOLD"),
    ];
    for row in rows {
        assert_eq!(over(&row).as_ref(), Some(&row));
    }
}

/// An older oso takes `then` for the tests of `build/`, whatever the row builds.
#[test]
fn the_tests_of_another_build_are_not_handed_over_as_those_of_build() {
    let of = |build: &str| {
        let row = of_cmake("", build, build);
        let CarriedKind::Row(row) = row.to_carry().unwrap().kind else {
            panic!("a row");
        };
        (row.then, row.tests_in)
    };
    assert_eq!(of("build"), (Some("ctest".to_owned()), None));
    assert_eq!(of("out"), (None, Some("out".to_owned())));
    // A second program that is not CMake's tests is not handed over.
    let mut other = of_cmake("", "out", "out");
    other.then.as_mut().unwrap().words.push("-N".to_owned());
    assert!(other.to_carry().is_none());
}

/// Else it would say how the tests of a build went that it did not make.
#[test]
fn a_row_that_tests_another_build_than_it_makes_does_not_come_back() {
    for (makes, tests) in [("out", "build"), ("build", "out"), ("out", "other")] {
        assert_eq!(over(&of_cmake("", makes, tests)), None, "{makes} {tests}");
    }
    let mut more = of_cmake("", "build", "build");
    more.words.push("--clean-first".to_owned());
    assert_eq!(over(&more), None);
    // Nor with none after it, by whatever words.
    for words in [&["--build", "build"][..], &["-B", "build"], &["."]] {
        let mut alone = of_cmake("", "build", "build");
        (alone.words, alone.then) = (strings(words), None);
        assert_eq!(over(&alone), None, "{words:?}");
    }
    // Only `cmake` has tests after it.
    let step = cmake::tests_in("build");
    let cargo = of_tests("cargo", "", TestTool::Cargo).followed_by(step);
    assert_eq!(over(&cargo), None);
}

#[test]
fn every_program_of_a_project_s_files_comes_back() {
    let builds = BUILDS.iter().map(|(_, program, _)| program);
    for program in builds.chain(LOCKS.iter().map(|(program, _)| program)) {
        assert!(Program::Named(program).is_listed(), "{program}");
    }
}

/// So that a tool added with a name that is not on the list fails its own tests.
#[test]
#[should_panic(expected = "sh is not in program/carried.rs")]
fn a_row_of_a_program_that_is_not_listed_is_a_fault() {
    let _ = of_tests("sh", "", TestTool::Cargo);
}

#[test]
fn every_tool_comes_back() {
    let (at, module) = ("a".to_owned(), "m".to_owned());
    let all = [
        TestTool::Cargo,
        TestTool::Go {
            at: at.clone(),
            module,
        },
        TestTool::Unittest,
        TestTool::Pytest,
        TestTool::Rspec,
        TestTool::Minitest,
        TestTool::Node { file: None },
        TestTool::Node {
            file: Some(at.clone()),
        },
        TestTool::Vitest { one: false },
        TestTool::Vitest { one: true },
        TestTool::Jest,
        TestTool::Dart { at: at.clone() },
        TestTool::Swift { at },
        TestTool::Xcodebuild,
        TestTool::Ctest,
        TestTool::Haskell {
            stack: true,
            packages: Vec::new(),
        },
        TestTool::Haskell {
            stack: false,
            packages: vec![
                ("a".to_owned(), "libs/a".to_owned()),
                ("b".to_owned(), String::new()),
            ],
        },
        TestTool::Gradle,
        TestTool::Maven,
    ];
    for one in all {
        assert_eq!(tool(&tool_words(&one)), Some(one));
    }
    for not in [
        &[][..],
        &["cargo", "x"],
        &["go", "a"],
        &["vitest", "two"],
        &["stack", "a"],
        &["gradle", "x"],
    ] {
        assert_eq!(tool(&strings(not)), None, "{not:?}");
    }
}

#[test]
fn a_row_with_a_part_that_oso_would_not_make_is_none() {
    let good = || {
        let command = of_tests("cargo", "", TestTool::Cargo).to_carry().unwrap();
        let CarriedKind::Row(row) = command.kind else {
            panic!("a row");
        };
        *row
    };
    assert!(Row::carried("x".into(), good()).is_some());
    let not = |change: &dyn Fn(&mut CarriedRow)| {
        let mut row = good();
        change(&mut row);
        assert_eq!(Row::carried("x".into(), row), None);
    };
    not(&|row| row.program = strings(&["named", "sh"]));
    not(&|row| row.below = "../other".into());
    not(&|row| row.below = "/other".into());
    not(&|row| row.then = Some("rm".into()));
    not(&|row| row.tests_in = Some("--version".into()));
    not(&|row| row.tests_in = Some("a b".into()));
    not(&|row| (row.then, row.tests_in) = (Some("ctest".into()), Some("out".into())));
    not(&|row| row.tests = Some(strings(&["other"])));
    not(&|row| row.own = Some(Vec::new()));
    not(&|row| row.own = Some(vec![strings(&["a", "b"])]));
    not(&|row| row.own = Some(vec![strings(&["a"]), strings(&["other"])]));
    // One that would not come back is not handed over.
    let mut other = of_tests("cargo", "", TestTool::Cargo);
    other.program = Program::Named("sh");
    assert!(other.to_carry().is_none());
}

#[test]
fn what_the_person_saw_comes_back() {
    let program = Program::Named("cargo");
    for own in [None, Some(own())] {
        let carried = agreed_to_carry(&program, own.as_ref()).unwrap();
        assert_eq!(agreed_carried(&carried), Some((program.clone(), own)));
    }
}
