//! Tests of the text of the view of the tests that failed (ADR 0361).
//!
//! Must not depend on: the editor, threads or processes.

use std::time::Duration;

use oso_core::editor::{RunPlace, RunSeverity};

use super::super::results::{Failure, Results};
use super::view;

fn place(path: &str, directory: Option<&str>, line: usize) -> RunPlace {
    RunPlace {
        range: None,
        severity: RunSeverity::Error,
        path: path.into(),
        directory: directory.map(Into::into),
        trace: None,
        line,
        column: None,
    }
}

fn failure(name: &str, place: Option<(&str, usize)>, message: &str) -> Failure {
    Failure {
        of: "src/lib.rs (shop)".into(),
        name: name.into(),
        message: message.into(),
        place: place.map(|(path, line)| (path.into(), line, None)),
        line: format!("---- {name} "),
        ..Failure::default()
    }
}

#[test]
fn each_failure_has_its_name_its_place_and_why() {
    let results = Results {
        passed: 14,
        failed: 3,
        early: 1,
        ignored: 1,
        failures: vec![
            failure("a::adds", Some(("src/a.rs", 5)), "no\n  left: 1"),
            failure("a::gives", None, "Error: \"bad\""),
            failure(
                "TestX",
                Some(("/w/sub/x_test.go", 6)),
                "    x_test.go:6: got\n        more",
            ),
            Failure {
                name: "tests/whole.rs".into(),
                message: "signal: 6".into(),
                early: true,
                ..Failure::default()
            },
        ],
        ..Results::default()
    };
    let places = [
        place("src/a.rs", None, 4),
        place("x_test.go", Some("/w/sub"), 6),
        place("src/a.rs", None, 5),
    ];
    let view = view("cargo test\n", &results, Duration::from_secs(63), &places);
    assert_eq!(
        view.text,
        "cargo test\n\
         ✗ 3 failed  1 program ended early  14 passed  1 ignored  1:03\n\n\
         ✗ a::adds  src/a.rs:5\n    no\n      left: 1\n\n\
         ✗ a::gives  in src/lib.rs (shop)\n    Error: \"bad\"\n\n\
         ✗ TestX  /w/sub/x_test.go:6\n    x_test.go:6: got\n        more\n\n\
         ✗ tests/whole.rs  ended early\n    signal: 6\n\n\
         n p next, RET go there, o whole output\n"
    );
    let numbers: Vec<Option<usize>> = view.failures.iter().map(|of| of.place).collect();
    assert_eq!(numbers, [Some(2), None, Some(1), None]);
    for failure in &view.failures {
        assert!(view.text[failure.start..].starts_with("✗ "));
    }
    let mut end = 0;
    for (range, _) in &view.marks {
        assert!(end <= range.start && view.text.get(range.clone()).is_some());
        end = range.end;
    }
}

#[test]
fn a_long_reason_is_cut_and_what_is_left_out_is_counted() {
    let long = (1..=12).map(|n| format!("line {n}\n")).collect::<String>();
    let results = Results {
        failed: 5,
        failures: vec![failure("a", None, &(long + &"x".repeat(5000)))],
        ..Results::default()
    };
    let text = view("t", &results, Duration::ZERO, &[]).text;
    assert!(
        text.contains("    line 8\n    … 5 more lines: o\n"),
        "{text}"
    );
    assert!(
        text.contains("\n4 more are in the whole output\n"),
        "{text}"
    );
}

#[test]
fn tests_that_passed_are_counted_alone_and_none_is_no_pass() {
    let of = |passed, ignored| {
        let results = Results {
            passed,
            ignored,
            ..Results::default()
        };
        view("t", &results, Duration::from_secs(2), &[])
    };
    assert_eq!(of(16, 1).text, "t\n✓ 16 passed  1 ignored  0:02\n");
    assert_eq!(of(0, 1).text, "t\nNo test ran  1 ignored  0:02\n");
    let quiet = Results {
        quiet: true,
        ..Results::default()
    };
    let text = view("t", &quiet, Duration::from_secs(2), &[]).text;
    assert_eq!(text, "t\n\u{2713} passed, with no counts told  0:02\n");
    assert!(of(16, 1).failures.is_empty());
}

/// A path from the top stands as it is, whatever directory its tool said it was in.
#[test]
fn a_failure_finds_its_place_by_a_path_from_the_top() {
    for path in ["/w/a.py", r"C:\w\a.py", "c:/w/a.py", r"\\host\w\a.py"] {
        let results = Results {
            failed: 1,
            failures: vec![failure("adds", Some((path, 5)), "no")],
            ..Results::default()
        };
        let places = [place(path, Some("/w/sub"), 5)];
        let view = view("pytest", &results, Duration::ZERO, &places);
        assert_eq!(view.failures[0].place, Some(0), "{path}");
    }
}
