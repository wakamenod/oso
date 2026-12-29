//! Tests of how a run of `swift test` is read, from what Swift 6.4.4 wrote on a small project (ADR 0361,
//! step 7), with the paths made plain.
//!
//! Must not depend on: the file system, threads or processes.

use proptest::prelude::*;

use super::{Results, TestTool};

/// What was read of `text`, and each line that was shown with a directory for its path.
fn read(text: &str) -> (Results, Vec<(String, String)>) {
    let mut reader = TestTool::Swift { at: "/w/p".into() }.reader();
    let (mut shown, mut from) = (String::new(), Vec::new());
    reader.read(text, &mut |piece, at| {
        shown.push_str(piece);
        from.extend(at.map(|at| (piece.trim_end().to_owned(), at.to_string())));
    });
    let (results, rest) = reader.finish();
    assert_eq!((shown.trim_end(), rest.as_str()), (text.trim_end(), ""));
    (results, from)
}

fn counts(results: &Results) -> [usize; 4] {
    let Results {
        passed,
        failed,
        ignored,
        early,
        ..
    } = results;
    [*passed, *failed, *ignored, *early]
}

/// Each failure's name, its file and line, and its words.
fn told(results: &Results) -> Vec<[String; 3]> {
    (results.failures.iter())
        .map(|of| {
            let place = of.place.as_ref();
            let place = place.map_or(String::new(), |(path, line, _)| format!("{path}:{line}"));
            [of.name.clone(), place, of.message.clone()]
        })
        .collect()
}

const BOTH: &str = r##"Test Suite 'All tests' started at 2026-12-29 15:02:27.356.
Test Suite 'PPackageTests.xctest' started at 2026-12-29 15:02:27.358.
Test Suite 'CrashTests' started at 2026-12-29 15:02:27.358.
Test Case '-[PTests.CrashTests testCrashes]' started.
Test Case '-[PTests.CrashTests testCrashes]' passed (0.000 seconds).
Test Case '-[PTests.CrashTests testHangs]' started.
Test Case '-[PTests.CrashTests testHangs]' passed (0.000 seconds).
Test Suite 'CrashTests' passed at 2026-12-29 15:02:27.359.
	 Executed 2 tests, with 0 failures (0 unexpected) in 0.001 (0.001) seconds
Test Suite 'OldTests' started at 2026-12-29 15:02:27.359.
Test Case '-[PTests.OldTests testAdds]' started.
Test Case '-[PTests.OldTests testAdds]' passed (0.000 seconds).
Test Case '-[PTests.OldTests testAddsBadly]' started.
/w/p/Tests/PTests/OldTests.swift:9: error: -[PTests.OldTests testAddsBadly] : XCTAssertEqual failed: ("2") is not equal to ("3") - in words
Test Case '-[PTests.OldTests testAddsBadly]' failed (0.212 seconds).
Test Case '-[PTests.OldTests testAddsMore]' started.
Test Case '-[PTests.OldTests testAddsMore]' passed (0.000 seconds).
Test Case '-[PTests.OldTests testAsync]' started.
/w/p/Tests/PTests/OldTests.swift:16: error: -[PTests.OldTests testAsync] : XCTAssertTrue failed
Test Case '-[PTests.OldTests testAsync]' failed (0.001 seconds).
Test Case '-[PTests.OldTests testByAHelper]' started.
/w/p/Tests/PTests/OsoHelp.swift:4: error: -[PTests.OldTests testByAHelper] : XCTAssertEqual failed: ("1") is not equal to ("2")
Test Case '-[PTests.OldTests testByAHelper]' failed (0.000 seconds).
Test Case '-[PTests.OldTests testLater]' started.
/w/p/Tests/PTests/OldTests.swift:15: -[PTests.OldTests testLater] : Test skipped - not yet
Test Case '-[PTests.OldTests testLater]' skipped (0.001 seconds).
Test Case '-[PTests.OldTests testPrints]' started.
Test Case '-[PTests.OldTests testPrints]' passed (0.000 seconds).
Test Case '-[PTests.OldTests testThrows]' started.
/w/p/Tests/PTests/OldTests.swift:13: error: -[PTests.OldTests testThrows] : failed: caught error: "OsoError()"
Test Case '-[PTests.OldTests testThrows]' failed (0.000 seconds).
Test Case '-[PTests.OldTests testTwice]' started.
/w/p/Tests/PTests/OldTests.swift:14: error: -[PTests.OldTests testTwice] : failed - one
/w/p/Tests/PTests/OldTests.swift:14: error: -[PTests.OldTests testTwice] : failed - two
Test Case '-[PTests.OldTests testTwice]' failed (0.000 seconds).
Test Suite 'OldTests' failed at 2026-12-29 15:02:27.574.
	 Executed 9 tests, with 1 test skipped and 6 failures (1 unexpected) in 0.215 (0.215) seconds
Test Suite 'PPackageTests.xctest' failed at 2026-12-29 15:02:27.574.
	 Executed 11 tests, with 1 test skipped and 6 failures (1 unexpected) in 0.216 (0.216) seconds
Test Suite 'All tests' failed at 2026-12-29 15:02:27.574.
	 Executed 11 tests, with 1 test skipped and 6 failures (1 unexpected) in 0.216 (0.218) seconds
one
two red
◇ Test run started.
↳ Testing Library Version: 2503
↳ Target Platform: arm64e-apple-macos14.0
◇ Suite NewTests started.
◇ Test freeAddsBadly() started.
◇ Suite Inner started.
◇ Test adds() started.
➜ Test later() skipped: "not yet"
◇ Test byAHelper() started.
◇ Test each(_:) started.
◇ Test "a name (1) of its own" started.
◇ Test addsBadly() started.
◇ Test freeAdds() started.
◇ Test deep() started.
◇ Test case passing 1 argument n → 1 to each(_:) started.
◇ Test case passing 1 argument n → 2 to each(_:) started.
◇ Test case passing 1 argument n → 3 to each(_:) started.
✔ Test freeAdds() passed after 0.001 seconds.
✔ Test adds() passed after 0.001 seconds.
✘ Test addsBadly() recorded an issue at NewTests.swift:12:13: Expectation failed: some
↳ some → nil
✘ Test "a name (1) of its own" recorded an issue at NewTests.swift:6:47: Expectation failed: 1 == 2
↳ 1 == 2 → false
✘ Test freeAddsBadly() recorded an issue at NewTests.swift:5:30: Expectation failed: osoAdd(1, 1) == 3
↳ in words
↳ osoAdd(1, 1) == 3 → false
↳   osoAdd(1, 1) → 2
✘ Test addsBadly() failed after 0.001 seconds with 1 issue.
✘ Test freeAddsBadly() failed after 0.001 seconds with 1 issue.
✘ Test byAHelper() recorded an issue at OsoHelp.swift:5:38: Expectation failed: a == b
↳ a == b → false
↳   a → 1
↳   b → 2
✘ Test deep() recorded an issue at NewTests.swift:18:25: Expectation failed: 1 == 2
↳ 1 == 2 → false
✘ Test "a name (1) of its own" failed after 0.001 seconds with 1 issue.
✘ Test each(_:) recorded an issue with 1 argument n → 2 at NewTests.swift:15:53: Expectation failed: n != 2
↳ n != 2 → false
↳   n → 2
✘ Test byAHelper() failed after 0.001 seconds with 1 issue.
✘ Test deep() failed after 0.001 seconds with 1 issue.
✘ Suite Inner failed after 0.001 seconds with 1 issue.
✘ Test each(_:) with 3 test cases failed after 0.001 seconds with 1 issue.
✘ Suite NewTests failed after 0.001 seconds with 4 issues.
✘ Test run with 9 tests in 2 suites failed after 0.001 seconds with 6 issues.
Note: Some test targets reported failures:
  - PPackageTests (XCTest)
  - PPackageTests (Swift Testing)
"##;

#[test]
fn both_libraries_add_up_and_each_failure_has_its_place() {
    let (results, from) = read(BOTH);
    // XCTest: 5, 5 and 1 of its 11. Swift Testing: 2, 6 and 1 of its 9.
    assert_eq!(counts(&results), [7, 11, 2, 0]);
    assert!(from.is_empty());
    let old = |line: usize| format!("/w/p/Tests/PTests/OldTests.swift:{line}");
    let told = told(&results);
    let told: Vec<[&str; 3]> = told
        .iter()
        .map(|of| of.each_ref().map(String::as_str))
        .collect();
    let words = "XCTAssertEqual failed: (\"2\") is not equal to (\"3\") - in words\n";
    assert_eq!(told[0], ["OldTests/testAddsBadly", &old(9), words]);
    assert_eq!(told[2][1], "/w/p/Tests/PTests/OsoHelp.swift:4");
    // One test with two failures is one that failed, and both are told.
    assert_eq!([told[4][0], told[5][0]], ["OldTests/testTwice"; 2]);
    let words = "Expectation failed: some\nsome → nil";
    assert_eq!(told[6], ["addsBadly()", "NewTests.swift:12", words]);
    assert_eq!(told[7][0], "\"a name (1) of its own\"");
    let words = "Expectation failed: osoAdd(1, 1) == 3\nin words\nosoAdd(1, 1) == 3 → false\n  osoAdd(1, 1) → 2";
    assert_eq!(told[8], ["freeAddsBadly()", "NewTests.swift:5", words]);
    assert_eq!(
        told[11][..2],
        ["each(_:) with 1 argument n → 2", "NewTests.swift:15"]
    );
    assert_eq!(told.len(), 12);
}

const CRASH: &str = r##"Test Suite 'Selected tests' started at 2026-12-29 15:02:42.134.
Test Suite 'PPackageTests.xctest' started at 2026-12-29 15:02:42.135.
Test Suite 'CrashTests' started at 2026-12-29 15:02:42.135.
Test Case '-[PTests.CrashTests testCrashes]' started.
PTests/OldTests.swift:21: Fatal error: ends here
Note: Some test targets reported failures:
  - PPackageTests (XCTest)
error: Process '/x/xctest -XCTest PTests.CrashTests/testCrashes,PTests.CrashTests/testHangs /w/p/.build/arm64-apple-macosx/debug/PPackageTests.xctest' exited with unexpected signal code 5
"##;

#[test]
fn a_crash_ends_the_program_early_and_its_file_is_looked_for_in_its_target() {
    let (results, from) = read(CRASH);
    assert_eq!(counts(&results), [0, 0, 0, 1]);
    let line = "PTests/OldTests.swift:21: Fatal error: ends here";
    assert_eq!(from, [(line.to_owned(), "/w/p/Tests".to_owned())]);
    let place = "PTests/OldTests.swift:21";
    assert_eq!(
        told(&results),
        [["CrashTests/testCrashes", place, "Fatal error: ends here\n"]]
    );
    let failure = &results.failures[0];
    assert!(failure.early);
    assert_eq!(
        failure.written.as_deref(),
        Some("/w/p/Tests/PTests/OldTests.swift")
    );
    // In the code that is tested, and in Swift's own library, which is no file of the project's.
    let begun = "Test Case '-[T.A testA]' started.\n";
    let (_, from) = read(&format!("{begun}P/a.swift:3: Assertion failed\n"));
    assert_eq!(from[0].1, "/w/p/Sources");
    let trap = "Swift/ContiguousArrayBuffer.swift:600: Fatal error: Index out of range\n";
    let (results, from) = read(&format!("{begun}{trap}"));
    assert_eq!((from.len(), told(&results)[0][1].as_str()), (0, ""));
}

/// A test that calls `exit(0)`: the program ends with 0, and no count comes.
#[test]
fn a_run_with_no_end_ended_early_and_what_ended_before_counts() {
    let text = "Test Case '-[T.A testA]' started.\nTest Case '-[T.A testA]' failed (0.1 seconds).\n\
                Test Case '-[T.A testB]' started.\n";
    let (results, _) = read(text);
    assert_eq!(counts(&results), [0, 1, 0, 1]);
    assert_eq!(told(&results)[0][0], "A/testB");
    let (results, _) =
        read("◇ Test run started.\n✘ Test a() failed after 0.1 seconds with 1 issue.\n");
    assert_eq!(counts(&results), [0, 1, 0, 1]);
    assert_eq!(told(&results)[0][0], "the test program");
}

#[test]
fn a_filter_that_matches_nothing_ran_no_test() {
    let none = "Building for debugging...\nBuild complete! (0.13s)\nwarning: No matching test cases were run\n";
    let zero = "Test Suite 'Selected tests' passed at 2026-12-29 15:02:27.574.\n\
                \t Executed 0 tests, with 0 failures (0 unexpected) in 0.000 (0.000) seconds\n\
                ◇ Test run started.\n✔ Test run with 0 tests in 0 suites passed after 0.001 seconds.\n";
    for text in [none, zero] {
        let (results, _) = read(text);
        assert!(results.none_ran() && results.failures.is_empty(), "{text}");
    }
}

/// As the open-source library of Linux writes them, by its source.
#[test]
fn the_form_of_linux_is_read_too() {
    let text = "Test Suite 'All tests' started at 2026-12-29 15:02:27.574\n\
                Test Case 'ATests.testBad' started at 2026-12-29 15:02:27.574\n\
                /w/p/Tests/T/a.swift:4: error: ATests.testBad : XCTAssertTrue failed - \n\
                Test Case 'ATests.testBad' failed (0.0 seconds)\n\
                Test Suite 'All tests' failed at 2026-12-29 15:02:27.574\n\
                \t Executed 2 tests, with 1 failure (0 unexpected) in 0.0 (0.0) seconds\n";
    let (results, _) = read(text);
    assert_eq!(counts(&results), [1, 1, 0, 0]);
    assert_eq!(
        told(&results)[0][..2],
        ["ATests/testBad", "/w/p/Tests/T/a.swift:4"]
    );
}

/// An error of the compiler's is no test's, nor is what a test prints.
#[test]
fn a_build_that_fails_has_no_results() {
    let text = "/w/T/a.swift:3:33: error: cannot convert value of type 'String' : no\n\
                P/a.swift:3: Fatal error: printed\n  Executed 3 tests, with 0 failures (0 unexpected)\n↳ x\n";
    let (results, from) = read(text);
    assert_eq!((counts(&results), from.len()), ([0; 4], 0));
    assert!(results.failures.is_empty());
}

proptest! {
    #[test]
    fn any_lines_are_read(
        lines in proptest::collection::vec(
            prop_oneof![
                proptest::sample::select(BOTH.lines().chain(CRASH.lines()).collect::<Vec<_>>())
                    .prop_flat_map(|line| (0..=line.chars().count())
                        .prop_map(move |end| line.chars().take(end).collect::<String>())),
                "[-◇✘↳ '.:a-z()\\[\\]]{0,30}",
            ],
            0..40,
        )
    ) {
        read(&lines.join("\n"));
    }
}
