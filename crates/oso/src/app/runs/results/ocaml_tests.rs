//! Tests of how a run of OCaml's tests is read, from what dune 3.25.0, alcotest 1.10.2, OUnit2 2.2.7 and ppx_inline_test
//! 0.17.1 wrote on small projects (ADR 0361, step 10b), with the paths made plain and the boxes made narrow. Of alcotest's
//! four failures two have their boxes here.
//!
//! Must not depend on: the file system, threads or processes.

use oso_core::editor::{RunPlace, RunText};
use proptest::prelude::*;

use super::{Results, TestTool};
use crate::app::shell_command::text::Decoder;

const WROTE: &str = include_str!("dune.txt");

/// What was written under the head `name`.
fn wrote(name: &str) -> &'static str {
    let mut parts = WROTE.split("### ").filter_map(|part| part.split_once('\n'));
    parts.find(|(head, _)| *head == name).unwrap().1
}

fn read(text: &str) -> Results {
    let mut reader = TestTool::Dune.reader();
    let mut shown = String::new();
    reader.read(text, &mut |piece, _| shown.push_str(piece));
    let (results, rest) = reader.finish();
    assert_eq!((shown.as_str(), rest.as_str()), (text, ""));
    results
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

/// Each failure's name, its place and its words, a line each.
fn told(results: &Results) -> Vec<(&str, String, String)> {
    (results.failures.iter())
        .map(|failure| {
            let place = failure.place.as_ref();
            let place = place.map_or(String::new(), |(path, line, column)| {
                let column = column.map_or(String::new(), |column| format!(":{column}"));
                format!("{path}:{line}{column}")
            });
            let words: Vec<&str> = failure.message.lines().map(str::trim).collect();
            (failure.name.as_str(), place, words.join("|"))
        })
        .collect()
}

fn failed(name: &'static str, place: &str, words: &str) -> (&'static str, String, String) {
    (name, place.to_owned(), words.to_owned())
}

#[test]
fn alcotests_tests_are_counted_by_their_lines_and_told_by_their_boxes() {
    let results = read(wrote("alcotest passes"));
    assert_eq!(counts(&results), [3, 0, 0, 0]);
    let results = read(wrote("alcotest fails"));
    assert_eq!(counts(&results), [1, 4, 1, 0]);
    assert_eq!(
        told(&results),
        [
            failed(
                "add no place",
                "alco_bad/alco_bad.ml:1:19",
                "FAIL sum||Expected: `5'|Received: `4'"
            ),
            failed(
                "add with a place",
                "alco_bad/alco_bad.ml:6:57",
                "FAIL text||Expected: `\"a\"'|Received: `\"b\"'"
            ),
            failed("a.b (c) raises", "", ""),
            failed("a.b (c) says much", "", ""),
        ]
    );
}

/// dune ends with 0 for a test that ends its program: only the missing last line tells it.
#[test]
fn a_run_of_alcotests_with_no_last_line_ended_early() {
    let results = read(wrote("alcotest leaves"));
    assert_eq!(counts(&results), [1, 0, 0, 1]);
    assert!(results.failures[0].early);
    assert_eq!(results.failures[0].name, "lib");
    let both = wrote("alcotest leaves").to_owned() + wrote("alcotest passes");
    assert_eq!(counts(&read(&both)), [4, 0, 0, 1]);
}

#[test]
fn ounits_failures_have_their_paths_and_no_place_in_its_log() {
    let results = read(wrote("ounit passes"));
    assert_eq!(counts(&results), [1, 0, 1, 0]);
    let results = read(wrote("ounit fails"));
    assert_eq!(counts(&results), [1, 2, 1, 0]);
    let told = told(&results);
    let names: Vec<_> = (told.iter())
        .map(|(name, place, _)| (*name, place.as_str()))
        .collect();
    assert_eq!(names, [("all raises", ""), ("all group fails", "")]);
    assert!(told[0].2.contains("Failure(\"on purpose\")"), "{told:?}");
    assert!(told[1].2.contains("expected: 1 but got: 2"), "{told:?}");
}

#[test]
fn inline_tests_have_their_names_and_groups() {
    let results = read(wrote("inline fails"));
    assert_eq!(counts(&results), [1, 4, 0, 0]);
    let told = told(&results);
    let names: Vec<_> = (told.iter())
        .map(|(name, place, _)| (*name, place.as_str()))
        .collect();
    assert_eq!(
        names,
        [
            ("false", "inline_bad/inline_bad.ml:1:1"),
            ("raises", "inline_bad/inline_bad.ml:2:1"),
            ("<<false>>", "inline_bad/inline_bad.ml:3:1"),
            ("group inner", "inline_bad/inline_bad.ml:6:3"),
        ]
    );
    assert!(
        told[1]
            .2
            .starts_with("raises threw (Failure \"on purpose\").")
    );
}

#[test]
fn a_changed_output_is_a_failure_at_the_first_line_that_changes() {
    for (name, file, place) in [
        ("expected in the file", "expect_bad/expect_bad.ml", 7),
        ("expected beside it", "text_bad/text_bad.expected", 2),
        ("cram fails", "cram/bad.t", 4),
    ] {
        let results = read(wrote(name));
        assert_eq!(counts(&results), [0, 1, 0, 0], "{name}");
        let told = told(&results);
        assert_eq!(
            (told[0].0, told[0].1.as_str()),
            (file, &*format!("{file}:{place}"))
        );
        assert!(
            told[0]
                .2
                .ends_with("|`dune promote` takes the new output over"),
            "{told:?}"
        );
    }
}

#[test]
fn a_program_of_no_library_is_one_test_by_its_name() {
    let results = read(wrote("a program fails"));
    let words = "before|Fatal error: exception Assert_failure(\"plain_bad/plain_bad.ml\", 3, 2)";
    assert_eq!(
        told(&results),
        [failed("plain_bad", "plain_bad/plain_bad.ml:3:3", words)]
    );
    // One that a library's failure explains is not counted again, whatever runs after it.
    let all = [
        "alcotest fails",
        "a program fails",
        "ounit fails",
        "alcotest passes",
    ]
    .map(wrote)
    .concat();
    assert_eq!(counts(&read(&all)), [5, 7, 2, 0]);
    // Nor does what comes after it with no rule named: that is another's.
    for (next, more) in [("expected beside it", 1), ("inline fails", 4)] {
        let results = read(&["a program fails", next].map(wrote).concat());
        assert_eq!(results.failed, 1 + more, "{next}");
        assert_eq!(results.failures[0].name, "plain_bad");
    }
}

/// Inline tests that pass tell nothing, nor does a build that failed.
#[test]
fn what_tells_nothing_is_no_result() {
    for text in ["", "Success\n", "1\n"] {
        let results = read(text);
        assert_eq!(counts(&results), [0; 4], "{text:?}");
        assert!(results.quiet && results.unbuilt == 0);
    }
    let results = read(wrote("not built"));
    assert_eq!((counts(&results), results.unbuilt), ([0; 4], 1));
    let own = "File \"dune\", line 1, characters 32-41:\nError: Library \"x\" not found.\n";
    assert_eq!((counts(&read(own)), read(own).unbuilt), ([0; 4], 1));
}

/// The view goes only to places that the reader of the whole output found too.
#[test]
fn each_failures_place_is_one_of_the_outputs() {
    let mut out = RunText::default();
    crate::app::runs::read::Reader::default().read(WROTE, &mut out);
    let results = read(WROTE);
    let places = (results.failures.iter()).filter_map(|failure| failure.place.as_ref());
    let mut seen = 0;
    for (path, line, _) in places {
        let found = |place: &RunPlace| place.path == *path && place.line == *line;
        assert!(out.places.iter().any(found), "{path}:{line}");
        seen += 1;
    }
    assert_eq!(seen, 11);
}

/// alcotest tells of each other test that it was skipped, and that is no count of this run's.
#[test]
fn one_test_alone_is_told_by_its_name_or_is_no_result() {
    let of = |name: &str, one: &str| {
        let mut reader = TestTool::Alcotest(one.to_owned()).reader();
        reader.read(wrote(name), &mut |_, _| {});
        reader.finish().0
    };
    let results = of("one fails", "add no place");
    assert_eq!(counts(&results), [0, 1, 0, 0]);
    assert_eq!(results.failures[0].name, "add no place");
    assert_eq!(counts(&of("one passes", "add passes")), [1, 0, 0, 0]);
    // A name that ends with a dot of its own.
    assert_eq!(of("one passes", "add passes.").instead, None);

    let other = of("one passes", "add another");
    assert_eq!(other.instead.as_deref(), Some("add passes"));
    assert!(other.no_good && other.passed == 0 && other.failures[0].name == "add another");
    let none = of("no such one", "add another");
    assert_eq!(none.instead.as_deref(), Some("none"));
    // What did not build says so itself.
    let unbuilt = of("not built", "add another");
    assert_eq!((unbuilt.instead, unbuilt.unbuilt), (None, 1));
}

/// A dune on Windows may end its lines with `\r\n`. A run's decoder takes the `\r` out before anything reads the
/// output, wherever a piece ends, and the results are the same without it too.
#[test]
fn lines_that_end_as_on_windows_are_read_as_any() {
    assert!(!WROTE.contains('\r'), "the fixture's own lines");
    for part in WROTE.split("### ").filter(|part| !part.is_empty()) {
        let (head, plain) = part.split_once('\n').unwrap();
        let crlf = plain.replace('\n', "\r\n");
        for size in [1, 7, crlf.len()] {
            let mut decoder = Decoder::default();
            let mut decoded = String::new();
            for piece in crlf.as_bytes().chunks(size) {
                decoded.push_str(&decoder.feed(piece));
            }
            decoded.push_str(&decoder.finish());
            assert_eq!(decoded, plain, "{head}, {size} at a time");
        }
        assert_eq!(read(&crlf), read(plain), "{head}");
    }
}

/// A warning in what was built for the tests says nothing of them, and no count is too large.
#[test]
fn a_warning_is_no_failure_and_large_counts_are_no_panic() {
    let warning = "File \"a.ml\", lines 3-5, characters 4-9:\n3 | ....(match\n4 |  x\nWarning 8 [partial-match]: no.\n";
    let results = read(&format!("{warning}{}", wrote("alcotest passes")));
    assert_eq!((counts(&results), results.unbuilt), ([3, 0, 0, 0], 0));
    let whole = "File \"b.ml\", line 1:\nError: The implementation b.ml does not match\n";
    assert_eq!(read(whole).unbuilt, 1);
    let most = usize::MAX;
    let text = format!(
        "FAILED {most} / {most} tests\nFAILED {most} / {most} tests\nRan: {most} tests in: 1\nOK\n"
    );
    assert_eq!(counts(&read(&text)), [most, most, 0, 0]);
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, failure_persistence: None, ..ProptestConfig::default() })]

    /// Lines in any order, cut anywhere: nothing panics, and each failure kept was counted.
    #[test]
    fn any_lines_are_read(lines in prop::collection::vec((0usize..400, 0usize..90), 0..60)) {
        let all: Vec<&str> = WROTE.lines().collect();
        let text: String = (lines.iter())
            .map(|(line, cut)| {
                let line = all[line % all.len()];
                format!("{}\n", &line[..line.floor_char_boundary((*cut).min(line.len()))])
            })
            .collect();
        let results = read(&text);
        prop_assert!(results.failures.iter().all(|failure| !failure.line.is_empty()));
    }
}
