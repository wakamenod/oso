//! Tests of how a run of `gradle test` with oso's script is read, from what Gradle 9.9.4 wrote on small projects
//! (ADR 0361, step 7d), with the paths made plain and most calls of JUnit's own left out.
//!
//! Must not depend on: the file system, threads or processes.

use proptest::prelude::*;

use super::{Results, TestTool};
use crate::app::runs::ended::{is_no_good, tested};
use crate::app::runs::view::view;
use crate::app::shell_command::text::End;

fn read(text: &str) -> Results {
    let mut reader = TestTool::Gradle.reader();
    let mut shown = String::new();
    reader.read(text, &mut |piece, _| shown.push_str(piece));
    assert_eq!(shown, text);
    reader.finish().0
}

fn counts(results: &Results) -> [usize; 3] {
    [results.passed, results.failed, results.ignored]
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

const FAILED: &str = r#"> Task :testClasses UP-TO-DATE

> Task :test FAILED

OneTest > caused() FAILED
    java.lang.RuntimeException: outer
        at p.OneTest.caused(OneTest.java:15)

        Caused by:
        java.lang.IllegalStateException: inner
            at p.OneTest.caused(OneTest.java:15)

OneTest > throwsOne() FAILED
    java.lang.IllegalStateException: one
    two
        at p.OneTest.throwsOne(OneTest.java:14)

OneTest > prints() STANDARD_OUT
    out
    put

OneTest > prints() STANDARD_ERROR
    err

OneTest > prints() PASSED

OneTest > byAHelper() FAILED
    org.opentest4j.AssertionFailedError: expected: <1> but was: <2>
        at app//org.junit.jupiter.api.Assertions.assertEquals(Assertions.java:531)
        at app//p.Help.same(Help.java:2)
        at app//p.OneTest.byAHelper(OneTest.java:13)

OneTest > adds() PASSED

OneTest > each(int) > [1] 1 PASSED

OneTest > each(int) > [2] 2 FAILED
    org.opentest4j.AssertionFailedError: expected: not equal but was: <2>
        at app//org.junit.jupiter.api.Assertions.assertNotEquals(Assertions.java:1981)
        at app//p.OneTest.each(OneTest.java:19)

OneTest > each(int) > [3] 3 PASSED

OneTest > hangs() PASSED

OneTest > later() SKIPPED

OneTest > a name (1) of its own FAILED
    org.opentest4j.AssertionFailedError: named
        at app//org.junit.jupiter.api.AssertionUtils.fail(AssertionUtils.java:38)
        at app//org.junit.jupiter.api.Assertions.fail(Assertions.java:138)
        at app//p.OneTest.named(OneTest.java:16)

OneTest > addsBadly() FAILED
    org.opentest4j.AssertionFailedError: in words ==> expected: <3> but was: <2>
        at app//org.junit.jupiter.api.Assertions.assertEquals(Assertions.java:563)
        at app//p.OneTest.addsBadly(OneTest.java:11)

OneTest > Inner > deep() FAILED
    org.opentest4j.AssertionFailedError: expected: <true> but was: <false>
        at app//org.junit.jupiter.api.Assertions.assertTrue(Assertions.java:183)
        at app//p.OneTest$Inner.deep(OneTest.java:20)
oso: 13 tests, 5 passed, 7 failed, 1 skipped
"#;

const PARTS: &str = r#"> Task :a:test FAILED

ATest > adds() FAILED
    org.opentest4j.AssertionFailedError: in a
        at app//org.junit.jupiter.api.AssertionUtils.fail(AssertionUtils.java:38)
        at app//org.junit.jupiter.api.Assertions.fail(Assertions.java:138)
        at app//p.ATest.adds(ATest.java:4)

ATest > more() PASSED
oso: 2 tests, 1 passed, 1 failed, 0 skipped

> Task :b:compileJava NO-SOURCE
> Task :b:processResources NO-SOURCE
> Task :b:classes UP-TO-DATE
> Task :b:compileTestJava
> Task :b:processTestResources NO-SOURCE
> Task :b:testClasses

> Task :b:test

BTest > adds() PASSED

BTest > more() PASSED
oso: 2 tests, 2 passed, 0 failed, 0 skipped
"#;

/// Its test calls `System.exit(0)`.
const ENDS: &str = r#"> Task :test

EndsTest > adds() SKIPPED
oso: 1 tests, 0 passed, 0 failed, 1 skipped
"#;

const NONE: &str = r#"> Task :test FAILED
oso: 0 tests, 0 passed, 0 failed, 0 skipped
"#;

#[test]
fn each_failure_has_its_reason_and_the_line_of_its_test() {
    let results = read(FAILED);
    assert_eq!(counts(&results), [5, 7, 1]);
    let not = "org.opentest4j.AssertionFailedError: ";
    let expected = [
        (
            "OneTest > caused()",
            15,
            "java.lang.RuntimeException: outer\nCaused by:\njava.lang.IllegalStateException: inner",
        ),
        (
            "OneTest > throwsOne()",
            14,
            "java.lang.IllegalStateException: one\ntwo",
        ),
        (
            "OneTest > byAHelper()",
            13,
            &format!("{not}expected: <1> but was: <2>"),
        ),
        (
            "OneTest > each(int) > [2] 2",
            19,
            &format!("{not}expected: not equal but was: <2>"),
        ),
        (
            "OneTest > a name (1) of its own",
            16,
            &format!("{not}named"),
        ),
        (
            "OneTest > addsBadly()",
            11,
            &format!("{not}in words ==> expected: <3> but was: <2>"),
        ),
        (
            "OneTest > Inner > deep()",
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

/// What Gradle wrote of a Kotlin class, whose test's name has blanks.
#[test]
fn a_kotlin_test_is_told_as_a_java_one() {
    let text = "> Task :test FAILED\n\nKtTest > adds two numbers() FAILED\n\
        \x20   org.opentest4j.AssertionFailedError: in words ==> expected: <3> but was: <2>\n\
        \x20       at app//org.junit.jupiter.api.Assertions.assertEquals(Assertions.java:563)\n\
        \x20       at app//p.KtTest.adds two numbers(KtTest.kt:10)\n\n\
        KtTest > adds() PASSED\n\nKtTest > Inner > deep() FAILED\n\
        \x20   java.lang.IllegalStateException: deep\n\
        \x20       at p.KtTest$Inner.deep(KtTest.kt:12)\n\
        oso: 3 tests, 1 passed, 2 failed, 0 skipped\n";
    let results = read(text);
    assert_eq!(counts(&results), [1, 2, 0]);
    let told: Vec<_> = (told(&results).into_iter())
        .map(|[name, place, _]| (name, place))
        .collect();
    let expected = [
        ("KtTest > adds two numbers()", "p/KtTest.kt:10"),
        ("KtTest > Inner > deep()", "p/KtTest.kt:12"),
    ];
    let expected = expected.map(|(name, place)| (name.to_owned(), place.to_owned()));
    assert_eq!(told, expected);
}

#[test]
fn the_parts_of_a_build_are_counted_together() {
    let results = read(PARTS);
    assert_eq!(counts(&results), [3, 1, 0]);
    let [[name, place, _]] = &told(&results)[..] else {
        panic!("one failure");
    };
    assert_eq!(
        (name.as_str(), place.as_str()),
        ("ATest > adds()", "p/ATest.java:4")
    );
}

#[test]
fn tests_that_did_not_run_are_not_passed() {
    // Gradle ends with 0 here.
    let results = read(ENDS);
    assert_eq!(counts(&results), [0, 0, 1]);
    assert!(results.none_ran());
    let results = read(NONE);
    assert_eq!((counts(&results), results.none), ([0; 3], None));
    let said = "> No tests found for given includes: [p.OneTest.noSuch](--tests filter)\n";
    let results = read(&format!("{NONE}{said}"));
    assert_eq!((counts(&results), results.none), ([0; 3], Some(1)));
}

/// One after a class that passed, and two beside each other.
#[test]
fn a_program_that_ended_early_is_told_by_its_class() {
    let early = |results: &Results| -> Vec<(String, bool)> {
        (results.failures.iter())
            .map(|of| (of.name.clone(), of.early))
            .collect()
    };
    let one = "> Task :test\n\nAFineTest > adds() PASSED\n\nEndsTest > adds() SKIPPED\n\
        oso: ended early: p.EndsTest\noso: 2 tests, 1 passed, 0 failed, 1 skipped\n";
    let results = read(one);
    assert_eq!((counts(&results), results.early), ([1, 0, 1], 1));
    assert_eq!(early(&results), [("p.EndsTest".to_owned(), true)]);
    let two = "> Task :test\n\nAlsoFineTest > adds() PASSED\n\nFineTest > adds() PASSED\n\n\
        FineTest > more() PASSED\n\nEndsTooTest > adds() SKIPPED\noso: ended early: p.EndsTooTest\n\n\
        EndsTest > adds() SKIPPED\noso: ended early: p.EndsTest\n\
        oso: 5 tests, 3 passed, 0 failed, 2 skipped\n";
    let results = read(two);
    assert_eq!((counts(&results), results.early), ([3, 0, 2], 2));
    let expected = ["p.EndsTooTest", "p.EndsTest"].map(|name| (name.to_owned(), true));
    assert_eq!(early(&results), expected);
}

/// The test `a()` failed, and the next one ended the program: Gradle does not tell the failure and ends with 0.
#[test]
fn a_failure_that_gradle_does_not_tell_leaves_no_good_run() {
    let text = "> Task :test\n\nFailsFirstTest > a() SKIPPED\noso: ended early: p.FailsFirstTest\n\
        oso: 1 tests, 0 passed, 0 failed, 1 skipped\n\nBUILD SUCCESSFUL in 975ms\n";
    let results = read(text);
    assert_eq!((counts(&results), results.early), ([0, 0, 1], 1));
    let end = End::Code(0);
    assert!(is_no_good(&results, &end));
    let said = tested(&results, &end);
    assert_eq!(said.as_deref(), Some("p.FailsFirstTest ended early"));
    let shown = view("gradle", &results, std::time::Duration::from_secs(3), &[]).text;
    let expected = "gradle\n✗ 1 program ended early  1 ignored  0:03\n\n\
        ✗ p.FailsFirstTest  ended early\n    Its program ended before its tests did.\n\
        \x20   Results may be missing, failures too.\n";
    assert!(shown.starts_with(expected), "{shown}");
}

/// Tests that are switched off or give up are no program that ended early.
#[test]
fn tests_that_are_switched_off_leave_a_good_run() {
    let text = "> Task :test\n\nEachOffTest > adds() SKIPPED\n\nEachOffTest > more() SKIPPED\n\n\
        FineTest > adds() PASSED\n\nFineTest > more() PASSED\n\nGivesUpTest > adds() SKIPPED\n\n\
        OffTest > adds() SKIPPED\noso: 6 tests, 2 passed, 0 failed, 4 skipped\n";
    let results = read(text);
    assert_eq!((counts(&results), results.early), ([2, 0, 4], 0));
    assert!(!is_no_good(&results, &End::Code(0)));
}

/// A build may have Gradle say less than oso's script asks for.
#[test]
fn the_counts_of_the_script_make_up_for_lines_that_are_not_there() {
    let text = "\nATest > adds() FAILED\n    java.lang.AssertionError\noso: 9 tests, 7 passed, 1 failed, 1 skipped\n";
    assert_eq!(counts(&read(text)), [7, 1, 1]);
    // The end of a run that was stopped is not there.
    assert_eq!(counts(&read("ATest > adds() PASSED\n")), [1, 0, 0]);
    let huge = "oso: 9 tests, 18446744073709551615 passed, 0 failed, 0 skipped\n".repeat(2);
    assert_eq!(counts(&read(&huge)), [usize::MAX, 0, 0]);
}

/// A class may have a name of its own, by which no call is known.
#[test]
fn a_failure_in_a_class_with_another_name_is_where_the_project_s_first_call_is() {
    let text = "Sums of all kinds > adds FAILED\n    kotlin.Error: no\n\
        \x20       at app//kotlin.test.AssertionsKt.fail(Assertions.kt:5)\n\
        \x20       at app//shop.SumsTest.adds two(SumsTest.kt:7)\n\
        \x20       at app//shop.Other.run(Other.kt:9)\n";
    let results = read(text);
    assert_eq!(told(&results)[0][1], "shop/SumsTest.kt:7");
}

proptest! {
    #[test]
    fn any_text_is_read_whatever_it_holds(
        pieces in prop::collection::vec(
            prop_oneof![
                Just("ATest > a() FAILED".to_owned()),
                Just("oso: 1 tests, 1 passed, 0 failed, 0 skipped".to_owned()),
                Just("        at app//p.ATest.a(ATest.java:4)".to_owned()),
                Just("    why".to_owned()),
                any::<String>(),
            ],
            0..20,
        )
    ) {
        let text: String = pieces.iter().map(|piece| piece.replace('\n', "") + "\n").collect();
        let results = read(&text);
        prop_assert!(results.failures.len() <= results.failed);
    }
}
