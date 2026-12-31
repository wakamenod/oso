//! Tests of what the echo area says of a run of tests (ADR 0361).
//!
//! Must not depend on: the editor, or a tool.

use super::super::End;
use super::super::results::{Failure, Results};
use super::{is_no_good, tested};

fn results(passed: usize, failed: usize, ignored: usize) -> Results {
    let failure = |at| Failure {
        name: format!("t{at}"),
        ..Failure::default()
    };
    Results {
        passed,
        failed,
        ignored,
        failures: (0..failed).map(failure).collect(),
        ..Results::default()
    }
}

/// dune says nothing of tests that pass, if their library does not.
#[test]
fn a_tool_that_tells_no_counts_is_said_to() {
    let quiet = |ignored| Results {
        quiet: true,
        ..results(0, 0, ignored)
    };
    let passed = "The tests passed, and told no counts";
    assert_eq!(said(&quiet(0), 0).as_deref(), Some(passed));
    assert_eq!(
        said(&quiet(0), 1),
        None,
        "it failed, and no failure was read"
    );
    assert_eq!(
        said(&quiet(1), 0).as_deref(),
        Some("No test ran: 1 ignored")
    );
}

/// Whatever the program ended with: it says nothing of the test that was asked for.
#[test]
fn another_test_than_the_one_asked_for_is_said() {
    let other = Results {
        instead: Some("add two".to_owned()),
        no_good: true,
        ..results(0, 1, 0)
    };
    for code in [0, 1] {
        assert_eq!(
            said(&other, code).as_deref(),
            Some("Not the test asked for: add two ran in its place")
        );
    }
    assert!(is_no_good(&other, &End::Code(0)));
}

fn said(results: &Results, code: i32) -> Option<String> {
    tested(results, &End::Code(code))
}

#[test]
fn a_run_of_tests_says_how_many_did_what_and_names_one_alone() {
    let is = |results: &Results, code, text: &str| {
        assert_eq!(said(results, code).as_deref(), Some(text));
    };
    is(&results(14, 0, 1), 0, "14 passed, 1 ignored");
    is(&results(14, 2, 1), 101, "2 failed, 14 passed, 1 ignored");
    is(&results(0, 0, 0), 0, "No test ran");
    is(&results(0, 0, 1), 0, "No test ran: 1 ignored");
    let only = |mut results: Results, name: &str| {
        results.only = Some(name.into());
        results
    };
    is(&only(results(1, 0, 0), "a::adds"), 0, "a::adds passed");
    is(&only(results(0, 1, 0), "a::adds"), 101, "a::adds failed");
    let long = format!("{}::adds", "a".repeat(100));
    let end = format!("\u{2026}{}::adds passed", "a".repeat(53));
    is(&only(results(1, 0, 0), &long), 0, &end);
}

/// A run that failed is never said to have passed, whatever its tests wrote, and one that ended with 0
/// never with failures as if they were none.
#[test]
fn how_the_program_ended_comes_first() {
    for (of, end) in [
        (results(3, 0, 0), End::Code(101)),
        (results(3, 0, 0), End::Signal("SIGSEGV".into())),
        (results(0, 0, 0), End::Code(1)),
        (results(3, 0, 0), End::Stopped),
        (results(3, 0, 0), End::Failed("no cargo".into())),
        (results(3, 1, 0), End::Code(0)),
    ] {
        assert_eq!(tested(&of, &end), None, "{end:?}");
    }
}

/// `flutter` ends with 0 when it is asked to end, and says itself that the run did not go well.
#[test]
fn a_run_that_its_tool_calls_no_good_one_failed_whatever_its_code() {
    let of = |failed| Results {
        no_good: true,
        ..results(3, failed, 0)
    };
    assert_eq!(said(&of(1), 0).as_deref(), Some("1 failed, 3 passed"));
    assert!(is_no_good(&of(1), &End::Code(0)) && !is_no_good(&results(3, 1, 0), &End::Code(0)));
    assert_eq!(tested(&of(1), &End::Stopped), None);
}

/// `cargo` ends with 0 also where a test called `exit(0)`, which is no pass.
#[test]
fn a_program_that_ended_early_is_said_in_a_run_that_ended_well() {
    let of = |passed| {
        let mut results = results(passed, 0, 0);
        results.early = 1;
        results.only = (passed == 1).then(|| "a::adds".into());
        results.failures.push(Failure {
            name: "src/lib.rs".into(),
            ..Failure::default()
        });
        results
    };
    let is = |passed, text: &str| assert_eq!(said(&of(passed), 0).as_deref(), Some(text));
    is(0, "src/lib.rs ended early");
    is(1, "1 program ended early, 1 passed");
    is(14, "1 program ended early, 14 passed");
    // A run that the person stopped ended early as they asked.
    assert_eq!(tested(&of(3), &End::Stopped), None);
}

/// A package of Go's whose program ended early has no failed test, and its run is no run with none.
#[test]
fn a_package_that_ended_early_is_said_so() {
    let early = |passed, failed| {
        let mut results = results(passed, failed, 0);
        results.early = 1;
        results.failures.push(Failure {
            name: "ex.com/m/gone".into(),
            ..Failure::default()
        });
        said(&results, 1).unwrap()
    };
    let mut unbuilt = results(3, 1, 0);
    unbuilt.unbuilt = 1;
    let of_all = "1 failed, 1 not built, 3 passed";
    assert_eq!(said(&unbuilt, 1).as_deref(), Some(of_all));
    // Alone, its errors are said, as any command's.
    unbuilt = results(3, 0, 0);
    unbuilt.unbuilt = 1;
    assert_eq!([said(&unbuilt, 1), said(&unbuilt, 0)], [None, None]);
    assert_eq!(early(0, 0), "ex.com/m/gone ended early");
    assert_eq!(early(2, 0), "1 program ended early, 2 passed");
    assert_eq!(early(2, 3), "3 failed, 1 program ended early, 2 passed");
}

/// A tool that does not tell which test ran: it is the one asked for, if one alone did.
#[test]
fn the_one_test_asked_for_is_named_where_one_alone_ran() {
    let ended = |of: Results, code| said(&of.of_one(Some("a adds")), code);
    assert_eq!(ended(results(1, 0, 5), 0).as_deref(), Some("a adds passed"));
    assert_eq!(ended(results(0, 1, 0), 1).as_deref(), Some("a adds failed"));
    assert_eq!(ended(results(2, 0, 0), 0).as_deref(), Some("2 passed"));
    assert_eq!(
        ended(results(0, 0, 6), 0).as_deref(),
        Some("No test ran: 6 ignored")
    );
    assert_eq!(
        said(&results(1, 0, 0).of_one(None), 0).as_deref(),
        Some("1 passed")
    );
    // How the program ended comes first.
    assert_eq!(ended(results(1, 0, 0), 1), None);
    let more = Results {
        files: 3,
        ..results(1, 0, 0)
    };
    assert_eq!(ended(more, 0).as_deref(), Some("1 passed; 3 files ran"));
    let told = Results {
        only: Some("its own".to_owned()),
        ..results(1, 0, 0)
    };
    assert_eq!(ended(told, 0).as_deref(), Some("its own passed"));
}
