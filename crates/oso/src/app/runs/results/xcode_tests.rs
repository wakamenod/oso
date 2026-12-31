//! Tests of how a run of `xcodebuild test` is read, from what Xcode 27.3 wrote on a small project (ADR 0361, step 9b), with
//! the paths made plain.
//!
//! Must not depend on: Xcode, the file system, threads or processes.

use super::{Results, TestTool};
use crate::app::runs::ended::tested;
use crate::app::shell_command::text::End;

/// What was read of `text`, in which `<ZWSP>` stands for the sign of no width.
fn read(text: &str) -> Results {
    let text = &text.replace("<ZWSP>", "\u{200b}");
    let mut reader = TestTool::Xcodebuild.reader();
    // Its files are where it says: no line has a directory of its own.
    reader.read(text, &mut |_, from| assert!(from.is_none()));
    reader.finish().0
}

fn counts(results: &Results) -> [usize; 4] {
    [
        results.passed,
        results.failed,
        results.ignored,
        results.early,
    ]
}

/// Each failure's name and its place.
fn told(results: &Results) -> Vec<(&str, String)> {
    (results.failures.iter())
        .map(|of| {
            let place = of.place.as_ref();
            let place = place.map_or(String::new(), |(path, line, _)| format!("{path}:{line}"));
            (of.name.as_str(), place)
        })
        .collect()
}

/// Both libraries, then what comes on the other stream. Some lines begin with a sign of no width.
const WHOLE: &str = r##"warning: Traditional headermap style is no longer supported; please migrate to using separate headermaps and set 'ALWAYS_SEARCH_USER_PATHS' to NO. (in target 'OsoTests' from project 'Oso')
Test Suite 'All tests' started at 2026-12-31 17:33:54.431.
Test Suite 'OsoTests.xctest' started at 2026-12-31 17:33:54.431.
Test Suite 'CrashTests' started at 2026-12-31 17:33:54.431.
Test Case '-[OsoTests.CrashTests testCrashes]' started.
Test Case '-[OsoTests.CrashTests testCrashes]' passed (0.001 seconds).
Test Case '-[OsoTests.CrashTests testHangs]' started.
Test Case '-[OsoTests.CrashTests testHangs]' passed (0.000 seconds).
Test Suite 'CrashTests' passed at 2026-12-31 17:33:54.433.
	 Executed 2 tests, with 0 failures (0 unexpected) in 0.001 (0.002) seconds
Test Suite 'OldTests' started at 2026-12-31 17:33:54.433.
Test Case '-[OsoTests.OldTests testAdds]' started.
Test Case '-[OsoTests.OldTests testAdds]' passed (0.000 seconds).
Test Case '-[OsoTests.OldTests testAddsBadly]' started.
/w/x/OsoTests/OldTests.swift:8: error: -[OsoTests.OldTests testAddsBadly] : XCTAssertEqual failed: ("2") is not equal to ("3") - in words
Test Case '-[OsoTests.OldTests testAddsBadly]' failed (0.789 seconds).
Test Case '-[OsoTests.OldTests testAddsMore]' started.
Test Case '-[OsoTests.OldTests testAddsMore]' passed (0.000 seconds).
Test Case '-[OsoTests.OldTests testAsync]' started.
/w/x/OsoTests/OldTests.swift:15: error: -[OsoTests.OldTests testAsync] : XCTAssertTrue failed
Test Case '-[OsoTests.OldTests testAsync]' failed (0.001 seconds).
Test Case '-[OsoTests.OldTests testByAHelper]' started.
/w/x/OsoTests/OsoHelp.swift:5: error: -[OsoTests.OldTests testByAHelper] : XCTAssertEqual failed: ("1") is not equal to ("2")
Test Case '-[OsoTests.OldTests testByAHelper]' failed (0.001 seconds).
Test Case '-[OsoTests.OldTests testLater]' started.
/w/x/OsoTests/OldTests.swift:14: -[OsoTests.OldTests testLater] : Test skipped - not yet
Test Case '-[OsoTests.OldTests testLater]' skipped (0.001 seconds).
Test Case '-[OsoTests.OldTests testPrints]' started.
one
two red
Test Case '-[OsoTests.OldTests testPrints]' passed (0.000 seconds).
Test Case '-[OsoTests.OldTests testThrows]' started.
/w/x/OsoTests/OldTests.swift:12: error: -[OsoTests.OldTests testThrows] : failed: caught error: "OsoError()"
Test Case '-[OsoTests.OldTests testThrows]' failed (0.001 seconds).
Test Case '-[OsoTests.OldTests testTwice]' started.
/w/x/OsoTests/OldTests.swift:13: error: -[OsoTests.OldTests testTwice] : failed - one
/w/x/OsoTests/OldTests.swift:13: error: -[OsoTests.OldTests testTwice] : failed - two
Test Case '-[OsoTests.OldTests testTwice]' failed (0.001 seconds).
Test Suite 'OldTests' failed at 2026-12-31 17:33:55.229.
	 Executed 9 tests, with 1 test skipped and 6 failures (1 unexpected) in 0.795 (0.796) seconds
Test Suite 'OsoTests.xctest' failed at 2026-12-31 17:33:55.229.
	 Executed 11 tests, with 1 test skipped and 6 failures (1 unexpected) in 0.796 (0.798) seconds
Test Suite 'All tests' failed at 2026-12-31 17:33:55.229.
	 Executed 11 tests, with 1 test skipped and 6 failures (1 unexpected) in 0.796 (0.799) seconds
◇ Test run started.
↳ Testing Library Version: 2503
↳ Target Platform: arm64e-apple-macos14.0
◇ Test "a name (1) of its own" started.
◇ Test freeAdds() started.
◇ Suite NewTests started.
◇ Test freeAddsBadly() started.
◇ Suite Inner started.
<ZWSP>➜ Test later() skipped: "not yet"
<ZWSP>◇ Test addsBadly() started.
✔ Test freeAdds() passed after 0.001 seconds.
◇ Test deep() started.
◇ Test adds() started.
◇ Test each(_:) started.
◇ Test byAHelper() started.
✔ Test adds() passed after 0.001 seconds.
◇ Test case passing 1 argument n → 1 to each(_:) started.
◇ Test case passing 1 argument n → 3 to each(_:) started.
◇ Test case passing 1 argument n → 2 to each(_:) started.
✘ Test "a name (1) of its own" recorded an issue at NewTests.swift:5:47: Expectation failed: 1 == 2
↳ 1 == 2 → false
✘ Test freeAddsBadly() recorded an issue at NewTests.swift:4:30: Expectation failed: osoAdd(1, 1) == 3
↳ in words
↳ osoAdd(1, 1) == 3 → false
↳   osoAdd(1, 1) → 2
<ZWSP>✘ Test addsBadly() recorded an issue at NewTests.swift:11:13: Expectation failed: some
↳ some → nil
✘ Test deep() recorded an issue at NewTests.swift:17:25: Expectation failed: 1 == 2
↳ 1 == 2 → false
✘ Test byAHelper() recorded an issue at OsoHelp.swift:6:38: Expectation failed: a == b
↳ a == b → false
↳   a → 1
↳   b → 2
<ZWSP>✘ Test addsBadly() failed after 0.001 seconds with 1 issue.
✘ Test freeAddsBadly() failed after 0.001 seconds with 1 issue.
✘ Test "a name (1) of its own" failed after 0.001 seconds with 1 issue.
✘ Test byAHelper() failed after 0.001 seconds with 1 issue.
✘ Test each(_:) recorded an issue with 1 argument n → 2 at NewTests.swift:14:53: Expectation failed: n != 2
↳ n != 2 → false
↳   n → 2
✘ Test deep() failed after 0.001 seconds with 1 issue.
<ZWSP>✘ Suite Inner failed after 0.001 seconds with 1 issue.
✘ Test each(_:) with 3 test cases failed after 0.001 seconds with 1 issue.
✘ Suite NewTests failed after 0.001 seconds with 4 issues.
✘ Test run with 9 tests in 2 suites failed after 0.001 seconds with 6 issues.

Test session results, code coverage, and logs:
	/w/results/2

Testing started

Failing tests:
	OldTests.testAddsBadly()
	OldTests.testAsync()
	OldTests.testByAHelper()
	OldTests.testThrows()
	OldTests.testTwice()
	OldTests.testTwice()
	Inner.deep()
	NewTests.addsBadly()
	NewTests.byAHelper()
	-[NewTests each(_:)]
	named()
	freeAddsBadly()

** TEST FAILED **
"##;

/// A test crashes; the tests start again without it, and the second counts say nothing of it.
const CRASH: &str = r##"Test Suite 'Selected tests' started at 2026-12-31 17:34:09.345.
Test Suite 'OsoTests.xctest' started at 2026-12-31 17:34:09.346.
Test Suite 'CrashTests' started at 2026-12-31 17:34:09.346.
Test Case '-[OsoTests.CrashTests testCrashes]' started.
OsoTests/OldTests.swift:20: Fatal error: ends here
2026-12-31 17:34:09.346917+0900 xctest[12313:520773161] OsoTests/OldTests.swift:20: Fatal error: ends here
2026-12-31 17:34:30.772429+0900 xctest[13697:520781267] [User Defaults] Disabling saving preferences for { com.apple.dt.xctest.tool, kCFPreferencesCurrentUser, current host, (null) } because home directory is inaccessible
2026-12-31 17:34:30.772632+0900 xctest[13697:520781267] [User Defaults] Disabling saving preferences for { com.apple.dt.xctest.tool, kCFPreferencesCurrentUser, any host, (null) } because home directory is inaccessible
2026-12-31 17:34:30.772649+0900 xctest[13697:520781267] [User Defaults] Disabling saving preferences for { kCFPreferencesAnyApplication, kCFPreferencesCurrentUser, current host, (null) } because home directory is inaccessible
2026-12-31 17:34:30.772655+0900 xctest[13697:520781267] [User Defaults] Disabling saving preferences for { kCFPreferencesAnyApplication, kCFPreferencesCurrentUser, any host, (null) } because home directory is inaccessible

Restarting after unexpected exit, crash, or test timeout; summary will include totals from previous launches.

Test Suite 'Selected tests' started at 2026-12-31 17:34:30.790.
Test Suite 'OsoTests.xctest' started at 2026-12-31 17:34:30.790.
Test Suite 'CrashTests' started at 2026-12-31 17:34:30.790.
Test Case '-[OsoTests.CrashTests testHangs]' started.
Test Case '-[OsoTests.CrashTests testHangs]' passed (0.001 seconds).
Test Suite 'CrashTests' passed at 2026-12-31 17:34:30.792.
	 Executed 1 test, with 0 failures (0 unexpected) in 0.001 (0.001) seconds
Test Suite 'OsoTests.xctest' passed at 2026-12-31 17:34:30.792.
	 Executed 1 test, with 0 failures (0 unexpected) in 0.001 (0.001) seconds
Test Suite 'Selected tests' passed at 2026-12-31 17:34:30.792.
	 Executed 1 test, with 0 failures (0 unexpected) in 0.001 (0.002) seconds

Test session results, code coverage, and logs:
	/w/results/8

Testing started
"##;

/// `-only-testing:OsoTests/NewTests/adds`, with no brackets.
const NO_BRACKETS: &str = r##"Test Suite 'Selected tests' started at 2026-12-31 17:34:02.042.
Test Suite 'OsoTests.xctest' started at 2026-12-31 17:34:02.042.
Test Suite 'OsoTests.xctest' passed at 2026-12-31 17:34:02.042.
	 Executed 0 tests, with 0 failures (0 unexpected) in 0.000 (0.000) seconds
Test Suite 'Selected tests' passed at 2026-12-31 17:34:02.043.
	 Executed 0 tests, with 0 failures (0 unexpected) in 0.000 (0.000) seconds
◇ Test run started.
↳ Testing Library Version: 2503
↳ Target Platform: arm64e-apple-macos14.0
◇ Suite NewTests started.
✔ Suite NewTests passed after 0.001 seconds.
✔ Test run with 0 tests in 1 suite passed after 0.001 seconds.

Test session results, code coverage, and logs:
	/w/results/5

** TEST SUCCEEDED **

Testing started
"##;

/// `-only-testing:OsoTests/OldTests/testNoSuch`.
const NO_SUCH: &str = r##"Test Suite 'Selected tests' started at 2026-12-31 17:34:07.205.
Test Suite 'OsoTests.xctest' started at 2026-12-31 17:34:07.205.
Test Suite 'OldTests' started at 2026-12-31 17:34:07.205.
Test Suite 'OldTests' passed at 2026-12-31 17:34:07.205.
	 Executed 0 tests, with 0 failures (0 unexpected) in 0.000 (0.000) seconds
Test Suite 'OsoTests.xctest' passed at 2026-12-31 17:34:07.205.
	 Executed 0 tests, with 0 failures (0 unexpected) in 0.000 (0.000) seconds
Test Suite 'Selected tests' passed at 2026-12-31 17:34:07.206.
	 Executed 0 tests, with 0 failures (0 unexpected) in 0.000 (0.001) seconds

Test session results, code coverage, and logs:
	/w/results/7

** TEST SUCCEEDED **

Testing started
"##;

/// The program of the tests could not start.
const NOT_BEGUN: &str = "\
Testing started
Testing failed:
\tPseudo Terminal Setup Error
\txctest encountered an error (Failed to install or launch the test runner.)

** TEST FAILED **
";

#[test]
fn both_libraries_add_up_and_each_failure_has_its_place() {
    let results = read(WHOLE);
    assert_eq!(counts(&results), [7, 11, 2, 0]);
    let old = |line| format!("/w/x/OsoTests/OldTests.swift:{line}");
    let new = |line| format!("NewTests.swift:{line}");
    assert_eq!(
        told(&results),
        [
            ("OldTests/testAddsBadly", old(8)),
            ("OldTests/testAsync", old(15)),
            (
                "OldTests/testByAHelper",
                "/w/x/OsoTests/OsoHelp.swift:5".to_owned()
            ),
            ("OldTests/testThrows", old(12)),
            ("OldTests/testTwice", old(13)),
            ("OldTests/testTwice", old(13)),
            ("\"a name (1) of its own\"", new(5)),
            ("freeAddsBadly()", new(4)),
            ("addsBadly()", new(11)),
            ("deep()", new(17)),
            ("byAHelper()", "OsoHelp.swift:6".to_owned()),
            ("each(_:) with 1 argument n → 2", new(14)),
        ]
    );
}

/// The last counts are of the tests without it, and have no failure.
#[test]
fn a_crash_is_a_failure_though_the_tests_start_again() {
    let results = read(CRASH);
    assert_eq!(counts(&results), [1, 0, 0, 1]);
    let place = "OsoTests/OldTests.swift:20".to_owned();
    assert_eq!(told(&results), [("CrashTests/testCrashes", place)]);
    let failure = &results.failures[0];
    assert!(failure.early && failure.written.is_none());
    assert_eq!(failure.message, "Fatal error: ends here\n");
    let said = tested(&results, &End::Code(65)).unwrap();
    assert_eq!(said, "1 program ended early, 1 passed");
    // Nor would an end with 0 make it a pass.
    assert_eq!(tested(&results, &End::Code(0)), Some(said));
}

#[test]
fn a_name_that_runs_no_test_is_no_pass() {
    for text in [NO_BRACKETS, NO_SUCH] {
        assert!(text.contains("** TEST SUCCEEDED **"));
        let said = tested(&read(text), &End::Code(0));
        assert_eq!(said.as_deref(), Some("No test ran"));
    }
}

/// How the program ended is said then, and no count.
#[test]
fn tests_that_never_began_have_no_counts() {
    let results = read(NOT_BEGUN);
    assert_eq!(counts(&results), [0; 4]);
    assert_eq!(tested(&results, &End::Code(65)), None);
}
