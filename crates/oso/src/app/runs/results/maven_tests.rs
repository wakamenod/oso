//! Tests of how a run of `mvn test` is read, from what Maven 3.10.3 with its test plugin 3.7.0 wrote on small projects
//! (ADR 0361, step 7e), with the paths made plain and most calls of JUnit's and Java's own left out.
//!
//! Must not depend on: the file system, threads or processes.

use proptest::prelude::*;

use super::{Results, TestTool};
use crate::app::runs::ended::tested;
use crate::app::shell_command::text::End;

fn read(text: &str) -> Results {
    let mut reader = TestTool::Maven.reader();
    let mut shown = String::new();
    reader.read(text, &mut |piece, _| shown.push_str(piece));
    assert_eq!(shown, text);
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

const FAILED: &str = r#"[INFO] Running p.OneTest
out
put
[ERROR] Tests run: 13, Failures: 5, Errors: 2, Skipped: 1, Time elapsed: 0.095 s <<< FAILURE! -- in p.OneTest
[ERROR] p.OneTest.caused -- Time elapsed: 0.022 s <<< ERROR!
java.lang.RuntimeException: outer
	at p.OneTest.caused(OneTest.java:15)
Caused by: java.lang.IllegalStateException: inner
	... 4 more

[ERROR] p.OneTest.throwsOne -- Time elapsed: 0.002 s <<< ERROR!
java.lang.IllegalStateException: 
one
two
	at p.OneTest.throwsOne(OneTest.java:14)

[ERROR] p.OneTest.byAHelper -- Time elapsed: 0.003 s <<< FAILURE!
org.opentest4j.AssertionFailedError: expected: <1> but was: <2>
	at p.Help.same(Help.java:2)
	at p.OneTest.byAHelper(OneTest.java:13)

[ERROR] p.OneTest.each(int)[2] -- Time elapsed: 0.002 s <<< FAILURE!
org.opentest4j.AssertionFailedError: expected: not equal but was: <2>
	at p.OneTest.each(OneTest.java:19)

[ERROR] p.OneTest.named -- Time elapsed: 0.002 s <<< FAILURE!
org.opentest4j.AssertionFailedError: named
	at p.OneTest.named(OneTest.java:16)

[ERROR] p.OneTest.addsBadly -- Time elapsed: 0.001 s <<< FAILURE!
org.opentest4j.AssertionFailedError: in words ==> expected: <3> but was: <2>
	at p.OneTest.addsBadly(OneTest.java:11)

[ERROR] p.OneTest.deep -- Time elapsed: 0.001 s <<< FAILURE!
org.opentest4j.AssertionFailedError: expected: <true> but was: <false>
	at p.OneTest$Inner.deep(OneTest.java:20)

[INFO] 
[INFO] Results:
[INFO] 
[ERROR] Failures: 
[ERROR]   OneTest.addsBadly:11 in words ==> expected: <3> but was: <2>
[ERROR]   OneTest.byAHelper:13 expected: <1> but was: <2>
[ERROR]   OneTest.deep expected: <true> but was: <false>
[ERROR]   OneTest.each:19 expected: not equal but was: <2>
[ERROR]   OneTest.named:16 named
[ERROR] Errors: 
[ERROR]   OneTest.caused:15 Runtime outer
[ERROR]   OneTest.throwsOne:14 IllegalState one
two
[INFO] 
[ERROR] Tests run: 13, Failures: 5, Errors: 2, Skipped: 1
[INFO] 
[INFO] ------------------------------------------------------------------------
[ERROR] BUILD FAILURE
[INFO] ------------------------------------------------------------------------
[INFO] Total time:  1.008 s
[INFO] Finished at: 2026-12-29T16:42:29+09:00
[INFO] ------------------------------------------------------------------------
[ERROR] Failed to execute goal org.apache.maven.plugins:maven-surefire-plugin:3.7.0:test (default-test) on project one: There are test failures.
[ERROR] 
"#;

const PART: &str = r#"[INFO] Running p.ATest
[ERROR] Tests run: 2, Failures: 1, Errors: 0, Skipped: 0, Time elapsed: 0.021 s <<< FAILURE! -- in p.ATest
[ERROR] p.ATest.adds -- Time elapsed: 0.011 s <<< FAILURE!
org.opentest4j.AssertionFailedError: in a
	at p.ATest.adds(ATest.java:4)

[INFO] 
[INFO] Results:
[INFO] 
[ERROR] Failures: 
[ERROR]   ATest.adds:4 in a
[INFO] 
[ERROR] Tests run: 2, Failures: 1, Errors: 0, Skipped: 0
[INFO] 
[INFO] ------------------------------------------------------------------------
[INFO] Reactor Summary for many 1:
[INFO] 
[INFO] b .................................................. SKIPPED
[INFO] many ............................................... SKIPPED
[ERROR] a .................................................. FAILURE [  0.883 s]
[INFO] ------------------------------------------------------------------------
[ERROR] BUILD FAILURE
[INFO] ------------------------------------------------------------------------
"#;

const PASSED: &str = r#"[INFO] Running p.BTest
[INFO] Tests run: 1, Failures: 0, Errors: 0, Skipped: 0, Time elapsed: 0.019 s -- in p.BTest
[INFO] 
[INFO] Results:
[INFO] 
[INFO] Tests run: 1, Failures: 0, Errors: 0, Skipped: 0
[INFO] 
[INFO] 
[INFO] -------------------------------< p:many >-------------------------------
[INFO] Building many 1                                                    [3/3]
[INFO]   from pom.xml
[INFO] --------------------------------[ pom ]---------------------------------
[INFO] ------------------------------------------------------------------------
[INFO] Reactor Summary for many 1:
[INFO] 
[INFO] a .................................................. SUCCESS [  0.364 s]
[INFO] b .................................................. SUCCESS [  0.554 s]
[INFO] many ............................................... SUCCESS [  0.001 s]
[INFO] ------------------------------------------------------------------------
[INFO] BUILD SUCCESS
[INFO] ------------------------------------------------------------------------
"#;

/// The class is there and has no such test. Maven ends with 0.
const NO_SUCH_TEST: &str = r#"[INFO] Results:
[INFO] 
[INFO] Tests run: 0, Failures: 0, Errors: 0, Skipped: 0
[INFO] 
[INFO] ------------------------------------------------------------------------
[INFO] BUILD SUCCESS
[INFO] ------------------------------------------------------------------------
"#;

const NO_SUCH_CLASS: &str = r#"[ERROR] BUILD FAILURE
[INFO] ------------------------------------------------------------------------
[INFO] Total time:  0.395 s
[INFO] Finished at: 2026-12-29T16:42:45+09:00
[INFO] ------------------------------------------------------------------------
[ERROR] Failed to execute goal org.apache.maven.plugins:maven-surefire-plugin:3.7.0:test (default-test) on project one: No tests matching pattern "NoSuch" were executed! (Set -Dsurefire.failIfNoSpecifiedTests=false to ignore this error.) -> [Help 1]
[ERROR] 
"#;

/// Its test calls `System.exit(0)`.
const ENDS: &str = r#"[INFO] Running p.EndsTest
[INFO] 
[INFO] Results:
[INFO] 
[INFO] Tests run: 0, Failures: 0, Errors: 0, Skipped: 0
[INFO] 
[INFO] ------------------------------------------------------------------------
[ERROR] BUILD FAILURE
[INFO] ------------------------------------------------------------------------
[ERROR] Failed to execute goal org.apache.maven.plugins:maven-surefire-plugin:3.7.0:test (default-test) on project ends: 
[ERROR] 
[ERROR] See /w/ends/target/surefire-reports for the individual test results.
[ERROR] See dump files (if any exist) [date].dump, [date]-jvmRun[N].dump and [date].dumpstream.
[ERROR] The forked VM terminated without properly saying goodbye. VM crash or System.exit called?
[ERROR] Process Exit Code: 0
[ERROR] Crashed tests:
[ERROR] p.EndsTest
[ERROR] org.apache.maven.surefire.booter.SurefireBooterForkException: The forked VM terminated without properly saying goodbye. VM crash or System.exit called?
[ERROR] Process Exit Code: 0
[ERROR] Crashed tests:
[ERROR] p.EndsTest
"#;

#[test]
fn each_failure_has_its_reason_and_the_line_of_its_test() {
    let results = read(FAILED);
    assert_eq!(counts(&results), [5, 7, 1, 0]);
    let not = "org.opentest4j.AssertionFailedError: ";
    let expected = [
        (
            "p.OneTest.caused",
            15,
            "java.lang.RuntimeException: outer\nCaused by: java.lang.IllegalStateException: inner",
        ),
        (
            "p.OneTest.throwsOne",
            14,
            "java.lang.IllegalStateException:\none\ntwo",
        ),
        (
            "p.OneTest.byAHelper",
            13,
            &format!("{not}expected: <1> but was: <2>"),
        ),
        (
            "p.OneTest.each(int)[2]",
            19,
            &format!("{not}expected: not equal but was: <2>"),
        ),
        ("p.OneTest.named", 16, &format!("{not}named")),
        (
            "p.OneTest.addsBadly",
            11,
            &format!("{not}in words ==> expected: <3> but was: <2>"),
        ),
        (
            "p.OneTest.deep",
            20,
            &format!("{not}expected: <true> but was: <false>"),
        ),
    ];
    let expected = expected.map(|(name, line, why)| {
        [
            name.to_owned(),
            format!("p/OneTest.java:{line}"),
            why.to_owned(),
        ]
    });
    assert_eq!(told(&results), expected);
}

#[test]
fn the_parts_of_a_build_are_counted_together() {
    let results = read(&format!("{PART}{PASSED}"));
    assert_eq!(counts(&results), [2, 1, 0, 0]);
    assert_eq!(told(&results)[0][1], "p/ATest.java:4");
    // A run that was stopped has no line that counts all.
    let stopped = PASSED.split("[INFO] Results:").next().unwrap();
    assert_eq!(counts(&read(stopped)), [1, 0, 0, 0]);
}

/// With `--fail-at-end`: `a` failed, `b`, which needs it, is left out, and `c` ran.
#[test]
fn a_part_that_is_left_out_makes_no_good_run() {
    let text = r#"[ERROR] p.ATest.adds -- Time elapsed: 0.016 s <<< FAILURE!
org.opentest4j.AssertionFailedError: in a
	at p.ATest.adds(ATest.java:4)

[INFO] Results:
[ERROR] Tests run: 2, Failures: 1, Errors: 0, Skipped: 0
[INFO] ------------------------------------------------------------------------
[INFO] Skipping b
[INFO] This project has been banned from the build due to previous failures.
[INFO] ------------------------------------------------------------------------
[INFO] Tests run: 2, Failures: 0, Errors: 0, Skipped: 0, Time elapsed: 0.023 s -- in p.CTest
[INFO] Results:
[INFO] Tests run: 2, Failures: 0, Errors: 0, Skipped: 0
[INFO] b .................................................. SKIPPED
[INFO] c .................................................. SUCCESS [  0.327 s]
[ERROR] a .................................................. FAILURE [  0.793 s]
"#;
    assert_eq!(counts(&read(text)), [3, 1, 0, 0]);
}

/// What Maven wrote of a Kotlin class: a name with blanks, and a class within it, which the failure's line leaves out.
#[test]
fn a_kotlin_test_is_told_as_a_java_one() {
    let text = r#"[INFO] Running p.KtTest
[ERROR] Tests run: 3, Failures: 1, Errors: 1, Skipped: 0, Time elapsed: 0.023 s <<< FAILURE! -- in p.KtTest
[ERROR] p.KtTest.adds two numbers -- Time elapsed: 0.011 s <<< FAILURE!
org.opentest4j.AssertionFailedError: in words ==> expected: <3> but was: <2>
	at org.junit.jupiter.api.Assertions.assertEquals(Assertions.java:563)
	at p.KtTest.adds two numbers(KtTest.kt:10)
	at java.base/java.lang.reflect.Method.invoke(Method.java:565)

[ERROR] p.KtTest.deep -- Time elapsed: 0.001 s <<< ERROR!
java.lang.IllegalStateException: deep
	at p.KtTest$Inner.deep(KtTest.kt:12)
	at java.base/java.lang.reflect.Method.invoke(Method.java:565)

[INFO] Results:
[ERROR] Failures: 
[ERROR]   KtTest.adds two numbers:10 in words ==> expected: <3> but was: <2>
[ERROR] Errors: 
[ERROR]   KtTest.deep » IllegalState deep
[ERROR] Tests run: 3, Failures: 1, Errors: 1, Skipped: 0
"#;
    let results = read(text);
    assert_eq!(counts(&results), [1, 2, 0, 0]);
    let not = "org.opentest4j.AssertionFailedError: ";
    let words = format!("{not}in words ==> expected: <3> but was: <2>");
    let expected = [
        ["p.KtTest.adds two numbers", "p/KtTest.kt:10", &words],
        [
            "p.KtTest.deep",
            "p/KtTest.kt:12",
            "java.lang.IllegalStateException: deep",
        ],
    ];
    assert_eq!(told(&results), expected.map(|of| of.map(str::to_owned)));
}

#[test]
fn a_run_with_no_such_test_is_not_a_good_one() {
    let results = read(NO_SUCH_TEST);
    assert!(results.none_ran());
    let said = tested(&results, &End::Code(0));
    assert_eq!(said.as_deref(), Some("No test ran"));
    let results = read(NO_SUCH_CLASS);
    assert!(results.none_ran());
    assert_eq!(results.none, Some(1));
}

/// Maven says twice which class it was.
#[test]
fn a_program_that_ends_before_its_tests_is_told_once() {
    let results = read(ENDS);
    assert_eq!(counts(&results), [0, 0, 0, 1]);
    let [failure] = &results.failures[..] else {
        panic!("one failure");
    };
    assert_eq!((failure.name.as_str(), failure.early), ("p.EndsTest", true));
}

/// As versions before 3 of Maven's test plugin wrote it.
#[test]
fn an_older_line_of_a_failure_is_read() {
    let text = "[ERROR] adds(p.OneTest)  Time elapsed: 0.01 s  <<< FAILURE!\n\
        java.lang.AssertionError\n\tat p.OneTest.adds(OneTest.java:5)\n";
    let results = read(text);
    assert_eq!(counts(&results), [0, 1, 0, 0]);
    let expected = [
        "adds(p.OneTest)",
        "p/OneTest.java:5",
        "java.lang.AssertionError",
    ];
    assert_eq!(told(&results), [expected.map(str::to_owned)]);
}

proptest! {
    #[test]
    fn any_text_is_read_whatever_it_holds(
        pieces in prop::collection::vec(
            prop_oneof![
                Just("[ERROR] p.A.a -- Time elapsed: 0 s <<< ERROR!".to_owned()),
                Just("[ERROR] Tests run: 1, Failures: 9, Errors: 18446744073709551615, Skipped: 1".to_owned()),
                Just("[ERROR] Crashed tests:".to_owned()),
                Just("\tat p.A.a(A.java:4)".to_owned()),
                any::<String>(),
            ],
            0..20,
        )
    ) {
        let text: String = pieces.iter().map(|piece| piece.replace('\n', "") + "\n").collect();
        let results = read(&text);
        prop_assert!(results.failures.len() <= results.failed.saturating_add(results.early));
    }
}
