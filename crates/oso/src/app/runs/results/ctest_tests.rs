//! Tests of how a run of `ctest --output-on-failure` is read, from what it wrote on a small project (ADR 0361,
//! step 9), with the paths made plain.
//!
//! Must not depend on: the file system, threads or processes.

use proptest::prelude::*;

use super::{Results, TestTool};

fn read(text: &str) -> Results {
    let mut reader = TestTool::Ctest.reader();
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

const FAILED: &str = "\
[100%] Built target crash
Test project /w/c/build
    Start 1: good one
1/4 Test #1: good one .........................   Passed    0.38 sec
    Start 2: bad one
2/4 Test #2: bad one ..........................***Failed    0.39 sec
/w/c/bad.c:3: error: 1 is not 2

    Start 3: crash one
3/4 Test #3: crash one ........................Subprocess aborted***Exception:   0.38 sec
Assertion failed: (1 == 2), function main, file crash.c, line 3.

    Start 4: missing
Could not find executable osotrial-no-such-program
Looked in the following places:
osotrial-no-such-program
4/4 Test #4: missing ..........................***Not Run   0.00 sec

25% tests passed, 3 tests failed out of 4

Total Test time (real) =   1.15 sec

The following tests FAILED:
\t  2 - bad one (Failed)
\t  3 - crash one (Subprocess aborted)
\t  4 - missing (Not Run)
Errors while running CTest
";

#[test]
fn each_failure_has_its_place_and_its_words() {
    let results = read(FAILED);
    assert_eq!(counts(&results), [1, 3, 0]);
    let expected = [
        ["bad one", "/w/c/bad.c:3", "/w/c/bad.c:3: error: 1 is not 2"],
        [
            "crash one",
            "crash.c:3",
            "Subprocess aborted\nAssertion failed: (1 == 2), function main, file crash.c, line 3.",
        ],
        [
            "missing",
            "",
            "Not Run\nCould not find executable osotrial-no-such-program",
        ],
    ];
    assert_eq!(told(&results), expected);
    assert!(
        results.failures[1]
            .line
            .starts_with("3/4 Test #3: crash one")
    );
}

#[test]
fn tests_that_pass_and_none_at_all_are_told() {
    let one = "Test project /w/c/build\n    Start 1: good one\n\
        1/1 Test #1: good one .........................   Passed    0.00 sec\n\n\
        100% tests passed, 0 tests failed out of 1\n\nTotal Test time (real) =   0.00 sec\n";
    let results = read(one);
    assert_eq!((counts(&results), results.none_ran()), ([1, 0, 0], false));
    let none = read("Test project /w/none/build\nNo tests were found!!!\n");
    assert_eq!((counts(&none), none.none_ran()), ([0; 3], true));
}

/// A build whose own commands print such lines, and one that failed, tell of no test.
#[test]
fn what_the_build_writes_is_no_test() {
    let results = read(
        "1/1 Test #1: x ...   Passed    0.00 sec\n2/2 Test #2: y ...***Failed    0.00 sec\n\
         /w/c/good.c:1:25: error: use of undeclared identifier 'nothing'\nmake: *** [all] Error 2\n",
    );
    assert_eq!(results, Results::default());
}

/// How each state is written stands in ctest's source; these were not tried.
#[test]
fn the_other_ends_of_a_test_are_read() {
    let results = read(
        "Test project /w\n\
         1/6 Test  #1: a ...***Skipped   0.01 sec\n\
         2/6 Test  #2: b ...***Not Run (Disabled)   0.00 sec\n\
         3/6 Test  #3: c ...***Timeout   1.50 sec\n\
         4/6 Test  #4: d ...***Exception: SegFault  0.02 sec\n\
         5/6 Test #15: e ....***Failed  Required regular expression not found. Regex=[x]   0.02 sec\n\
         6/6 Test #16: f ... g ......   Passed  120.02 sec\n",
    );
    assert_eq!(counts(&results), [1, 3, 2]);
    let words: Vec<String> = told(&results)
        .into_iter()
        .map(|[_, _, words]| words)
        .collect();
    assert_eq!(
        words,
        [
            "Timeout",
            "Exception: SegFault",
            "Required regular expression not found. Regex=[x]"
        ]
    );
}

/// The reason of a failure may break its line, which is then no line of a test: the last count has it.
#[test]
fn a_failure_whose_line_is_broken_is_counted() {
    let results = read(
        "Test project /w\n1/2 Test #1: a ...***Failed  Error regular expression found in output. Regex=[x\n\
         y]  0.01 sec\n2/2 Test #2: b ...   Passed    0.00 sec\n\n\
         50% tests passed, 1 tests failed out of 2\n",
    );
    assert_eq!(counts(&results), [1, 1, 0]);
}

/// The forms of the libraries that tests of C and C++ use, and lines with a number that are no place.
#[test]
fn a_failure_s_place_is_the_first_that_its_program_names() {
    for (line, place) in [
        ("/w/t.cpp:12: Failure", "/w/t.cpp:12"),
        (
            "t: crash.c:3: main: Assertion `1 == 2' failed.",
            "crash.c:3",
        ),
        (
            "Assertion failed: (f(\", file x\")), function main, file a b.c, line 7.",
            "a b.c:7",
        ),
        ("at 12:30 it began", ""),
        ("Expected: 3", ""),
        ("  Actual: 4:5", ""),
    ] {
        let text = format!(
            "Test project /w\n1/1 Test #1: a ...***Failed    0.0 sec\nfirst\n{line}\n/w/u.c:9: no\n"
        );
        let expected = if place.is_empty() { "/w/u.c:9" } else { place };
        assert_eq!(told(&read(&text))[0][1], expected, "{line}");
    }
}

proptest! {
    /// Any lines are read with no panic, and no more is counted than there are lines.
    #[test]
    fn any_text_is_read(lines in proptest::collection::vec(
        prop_oneof![
            any::<String>(),
            Just("Test project /w".to_owned()),
            Just("    Start 1: a".to_owned()),
            "[0-9]{1,3}/9 Test #[0-9]: .{0,9} \\.{2,4}(   Passed |é?\\*\\*\\*.{0,9}) +0.1 sec",
        ], 0..30)
    ) {
        let text: String = lines.iter().map(|line| line.replace('\n', " ") + "\n").collect();
        let results = read(&text);
        prop_assert!(counts(&results).iter().sum::<usize>() <= lines.len());
    }
}
