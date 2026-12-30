//! Tests of how a run of Haskell's tests is read, from what Cabal 3.16, Stack 3.11, hspec 2.11, tasty 1.5
//! and HUnit 1.6 wrote on small projects (ADR 0361, step 7c), with the paths made plain. The two packages of
//! Stack's have a program of their own that writes hspec's last line.
//!
//! Must not depend on: the file system, threads or processes.

use std::path::Path;

use proptest::prelude::*;

use super::{Results, TestTool};

/// What was read of `text`, and each line that names a Haskell file, with the directory it was shown with.
fn read(text: &str, stack: bool, packages: &[(&str, &str)]) -> (Results, Vec<[String; 2]>) {
    let packages = packages.iter();
    let packages = packages
        .map(|(name, at)| ((*name).to_owned(), (*at).to_owned()))
        .collect();
    let mut reader = TestTool::Haskell { stack, packages }.reader();
    let (mut shown, mut from) = (String::new(), Vec::new());
    reader.read(text, &mut |piece, at| {
        shown.push_str(piece);
        if piece.contains(".hs:") {
            let at = at.map_or(String::new(), ToString::to_string);
            from.push([piece.trim().to_owned(), at]);
        }
    });
    let (results, rest) = reader.finish();
    assert_eq!((shown.trim_end(), rest.as_str()), (text.trim_end(), ""));
    (results, from)
}

/// How many passed, failed, were ignored and ended early.
fn counts(results: &Results) -> [usize; 4] {
    [
        results.passed,
        results.failed,
        results.ignored,
        results.early,
    ]
}

/// `below` in the directory `at` with its line, as a failure's place has it on this system.
fn in_directory(at: &str, below: &str) -> String {
    Path::new(at).join(below).display().to_string()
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

const CABAL: &str = include_str!("haskell/cabal.txt");

#[test]
fn three_libraries_run_by_cabal_add_up() {
    let (results, from) = read(CABAL, false, &[("runs", "/w/p")]);
    // hspec's 4, 3 and 2; tasty's 1 and 3; HUnit's 1 and 2.
    assert_eq!(counts(&results), [6, 8, 2, 0]);
    let backtrace = "Exception: odd\n\nHasCallStack backtrace:\n  error, called at src/Sums.hs:9:17 in runs-0.1.0.0-inplace:Sums";
    let expected = [
        [
            "Weather.Even.even is small",
            "test/Weather/EvenSpec.hs:8",
            "Falsified (after 18 tests and 3 shrinks):\n  10",
        ],
        [
            "Weather.Sums.add adds two more",
            "test/Weather/SumsSpec.hs:10",
            "expected: 5\n but got: 4",
        ],
        [
            "Weather.Sums.halve throws",
            "src/Sums.hs:9",
            "uncaught exception: ErrorCall\nodd",
        ],
        [
            "All add adds two more",
            "test-tasty/Main.hs:11",
            "expected: 5\n but got: 4",
        ],
        ["All halve throws", "src/Sums.hs:9", backtrace],
        ["All halve says", "test-tasty/Main.hs:15", "not small"],
        [
            "adds more",
            "test-unit/Main.hs:9",
            "expected: 5\n but got: 4",
        ],
        ["throws", "", "odd"],
    ];
    let expected = expected.map(|[name, below, words]| {
        let place = if below.is_empty() {
            String::new()
        } else {
            in_directory("/w/p", below)
        };
        [name.to_owned(), place, words.to_owned()]
    });
    assert_eq!(told(&results), expected);
    let written = results.failures[1].written.as_deref();
    assert_eq!(written, Some("test/Weather/SumsSpec.hs"));
    assert!(CABAL.contains(&results.failures[4].line));
    assert!(from.iter().all(|[_, at]| at == "/w/p"), "{from:?}");
}

/// The package's directory is known from the line that says what is built, though no path tells it.
#[test]
fn an_error_of_a_package_below_the_project_has_its_directory() {
    let text = "Configuring library for a-b-0.1...\nsrc/A.hs:6:7: error: [GHC-83865]\n\
                Building test suite 'spec' for sub-1.2.3...\nsrc/A.hs:4:7: error: [GHC-83865]\n\
                Building library for other-0.1...\nsrc/A.hs:1:1: error: [GHC-83865]\n";
    let (results, from) = read(text, false, &[("a-b", "/w/p"), ("sub", "/w/p/sub")]);
    let from: Vec<&str> = from.iter().map(|[_, at]| at.as_str()).collect();
    assert_eq!(from, ["/w/p", "/w/p/sub", ""]);
    assert_eq!(counts(&results), [0; 4]);
}

#[test]
fn packages_that_stack_runs_at_once_are_told_apart() {
    let packages = [("st", "/w/p"), ("sub", "/w/p/sub")];
    let (results, _) = read(include_str!("haskell/stack.txt"), true, &packages);
    assert_eq!(counts(&results), [8, 6, 4, 0]);
    // Its program told no failure by itself, so each suite stands for its own.
    let names: Vec<_> = results
        .failures
        .iter()
        .map(|of| (of.name.as_str(), of.early))
        .collect();
    assert_eq!(names, [("spec", false), ("spec", false)]);
    // With one suite its lines have no name before them.
    let (results, _) = read(include_str!("haskell/stack-one.txt"), true, &packages);
    assert_eq!(counts(&results), [4, 3, 2, 0]);

    let mixed = "st > test (suite: spec)\nsub> test (suite: spec)\nst > Failures:\nsub> Failures:\n\
                 st >   test/A.hs:1:2: \nsub>   test/B.hs:3:4: \nsub>   1) b\nst >   1) a\n\
                 sub>        of b\nst >        of a\nst > 1 example, 1 failure\n\
                 sub> 1 example, 1 failure\nst > Test suite spec failed\nsub> Test suite spec failed\n";
    let (results, from) = read(mixed, true, &packages);
    assert_eq!(counts(&results), [0, 2, 0, 0]);
    assert_eq!(
        told(&results),
        [
            ["a", &in_directory("/w/p", "test/A.hs:1"), "of a"],
            ["b", &in_directory("/w/p/sub", "test/B.hs:3"), "of b"]
        ]
    );
    let from: Vec<&str> = from.iter().map(|[_, at]| at.as_str()).collect();
    assert_eq!(from, ["/w/p", "/w/p/sub"]);
}

/// As in a project of `package.yaml`s that Stack has not made the `.cabal` files of yet.
#[test]
fn packages_that_stack_names_first_are_told_apart_too() {
    let stack = include_str!("haskell/stack.txt");
    let (results, from) = read(stack, true, &[]);
    assert_eq!(counts(&results), [8, 6, 4, 0]);
    assert!(from.iter().all(|[_, at]| at.is_empty()), "{from:?}");
    // What a test writes is no package's name by itself.
    let own = "a> 9 examples, 1 failure\ntest (suite: spec)\n> 1 example, 0 failures\n1 example, 0 failures\n";
    let (results, _) = read(own, true, &[]);
    assert_eq!(counts(&results), [1, 0, 0, 0]);
}

/// As Cabal wrote it for one test, for a filter that matched nothing, and for suites of other libraries.
#[test]
fn a_suite_tells_one_test_or_none_or_only_how_it_ended() {
    let run = |inner: &str, end: &str| {
        let text = format!("Test suite a: RUNNING...\n{inner}Test suite a: {end}\n");
        read(&text, false, &[]).0
    };
    let none = run(
        "\n\nFinished in 0.0001 seconds\n0 examples, 0 failures\n",
        "PASS",
    );
    assert!(none.none_ran());
    assert!(run("\nAll 0 tests passed (0.00s)\n", "PASS").none_ran());
    let one = run(
        "All\n  add\n    adds two: OK\n\nAll 1 tests passed (0.00s)\n",
        "PASS",
    );
    assert_eq!(counts(&one), [1, 0, 0, 0]);
    let one = run("A\n  adds [\u{2714}]\n\n1 example, 0 failures\n", "PASS");
    assert_eq!(counts(&one), [1, 0, 0, 0]);

    // No counts: the suite is the test.
    assert_eq!(counts(&run("fine\n", "PASS")), [1, 0, 0, 0]);
    let failed = run("not fine\n", "FAIL");
    assert_eq!(counts(&failed), [0, 1, 0, 0]);
    assert_eq!(failed.failures[0].name, "a");
}

/// A test that ends the program, with 0 or not, is not taken for one that passed.
#[test]
fn a_suite_that_began_and_told_no_counts_ended_early() {
    for end in ["PASS", "FAIL"] {
        for began in ["  adds [\u{2714}]\n", "All\n  adds: OK (0.10s)\n"] {
            let text = format!("Test suite a: RUNNING...\n{began}Test suite a: {end}\n");
            let results = read(&text, false, &[]).0;
            assert_eq!(counts(&results), [0, 0, 0, 1], "{text}");
        }
    }
    let after = "Test suite a: RUNNING...\n2 examples, 0 failures\nTest suite a: FAIL\n";
    let results = read(after, false, &[]).0;
    assert_eq!(counts(&results), [2, 0, 0, 1]);
    assert!(results.failures[0].early);
}

proptest! {
    /// Any lines are shown as they came, and nothing in them stops the reader.
    #[test]
    fn any_lines_are_read(
        lines in prop::collection::vec(
            prop_oneof![
                "[ a-z>:()#\u{e9}\u{2714}0-9]{0,24}",
                prop::sample::select(CABAL.lines().map(str::to_owned).collect::<Vec<_>>()),
                prop::sample::select(vec![
                    "st > x: FAIL".to_owned(),
                    "sub> Failures:".to_owned(),
                    "  9) a".to_owned(),
                    "\u{e9}\u{e9}\u{e9}\u{e9}".to_owned(),
                    "Cases: 1  Tried: 9  Errors: 9  Failures: 99999999999999999999".to_owned(),
                    "9 out of 1 tests failed (0s)".to_owned(),
                ]),
            ],
            0..40,
        ),
        stack: bool,
    ) {
        read(&(lines.join("\n") + "\n"), stack, &[("st", "/w"), ("sub", "/w/sub")]);
    }
}
