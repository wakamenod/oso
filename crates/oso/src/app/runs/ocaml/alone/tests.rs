//! Tests of which one of alcotest's tests can run alone, on texts as a person writes them.
//!
//! Must not depend on: a grammar, the disk or a process. The tests in a text are given as oso's worker finds them.

use super::*;

/// The tests of `text`: each `test_case "NAME"` up to its last word, in the group that `"GROUP", [` begins.
fn tests(text: &str) -> Vec<NamedTest> {
    let mut group = Vec::new();
    let mut found = Vec::new();
    for (at, _) in text.char_indices() {
        let quoted = |from: usize| {
            text[from..]
                .split('"')
                .nth(1)
                .unwrap_or_default()
                .to_owned()
        };
        if let Some(rest) = text[at..].strip_prefix("G\"") {
            group = vec![rest.split('"').next().unwrap().to_owned()];
        }
        let own = text[at..].starts_with("test_case ") || text[at..].starts_with("helper ");
        if own {
            let start = text[..at]
                .rfind([' ', '(', '[', ';'])
                .map_or(0, |before| before + 1);
            let start = if text[start..at].ends_with('.') {
                start
            } else {
                at
            };
            let end = at + text[at..].find(" f").unwrap() + 2;
            found.push(NamedTest {
                name: quoted(at),
                modules: group.clone(),
                range: start..end,
                call: true,
                arguments: None,
            });
        }
    }
    found
}

/// The number of each test in `text`, whose groups' names have a `G` before them that is taken out.
fn numbers(text: &str) -> Vec<Option<usize>> {
    let found = tests(text);
    // The mark goes, and what stands after it moves one back.
    let marks: Vec<usize> = text.match_indices("G\"").map(|(at, _)| at).collect();
    let moved = |at: usize| at - marks.iter().filter(|mark| **mark < at).count();
    let found: Vec<NamedTest> = (found.into_iter())
        .map(|test| NamedTest {
            range: moved(test.range.start)..moved(test.range.end),
            ..test
        })
        .collect();
    let text = Rope::from(text.replace("G\"", "\"").as_str());
    (0..found.len())
        .map(|at| number(&found, at, &text))
        .collect()
}

#[test]
fn a_test_in_a_list_that_is_written_out_has_its_number() {
    let text = "let () = run \"lib\" [\n  G\"add\", [ test_case \"a\" `Quick f; test_case \"b\" `Slow f ];\n  \
                (G\"sub\", [\n    (* one (* in *) one; two *)\n    Alcotest.test_case \"c\" `Quick f;\n    \
                A.(test_case \"d\" `Quick f);\n    (test_case \"e\" `Quick f)\n  ]) ]\n";
    assert_eq!(numbers(text), [Some(0), Some(1), Some(0), Some(1), Some(2)]);
}

#[test]
fn where_the_number_is_not_sure_there_is_none() {
    for (text, expected) in [
        // One that a helper makes counts too, but how many it makes is not known.
        (
            "G\"a\", [ test_case \"x\" `Quick f; helper \"y\" f; test_case \"z\" `Quick f ]",
            vec![Some(0), None, None],
        ),
        (
            "G\"a\", [ test_case \"x\" `Quick f; other; test_case \"z\" `Quick f ]",
            vec![Some(0), None],
        ),
        ("G\"a\", more @ [ test_case \"x\" `Quick f ]", vec![None]),
        ("let l = [ test_case \"x\" `Quick f ]", vec![None]),
        ("G\"\", [ test_case \"x\" `Quick f ]", vec![None]),
        (
            "G\"a\", [ test_case \"x\" `Quick f; (* \" *) test_case \"z\" `Quick f ]",
            vec![Some(0), None],
        ),
        // Two groups of one name, one after the other, are two.
        (
            "G\"a\", [ test_case \"x\" `Quick f ]; G\"a\", [ test_case \"z\" `Quick f ]",
            vec![Some(0), Some(0)],
        ),
    ] {
        assert_eq!(numbers(text), expected, "{text}");
    }
}

#[test]
fn a_group_is_asked_for_by_its_very_name() {
    assert_eq!(pattern("add two").as_deref(), Some("^add two$"));
    assert_eq!(pattern("a.b (c)").as_deref(), Some(r"^a\.b \(c\)$"));
    assert_eq!(
        pattern("\u{e9}|[x]*").as_deref(),
        Some("^\u{e9}\\|\\[x\\]\\*$")
    );
    for no in ["%{env:HOME=x}", "a\nb"] {
        assert_eq!(pattern(no), None);
    }
}

#[test]
fn only_a_test_that_dune_adds_nothing_to_runs_alone() {
    for text in [
        "(test (name a))",
        "; tests\n(library (name b))\n(tests\n (names b a) ; two\n (libraries alcotest \"x y\"))",
        "(test (name a) (modules a) (preprocess (pps ppx_deriving.show)))",
    ] {
        assert!(is_plain_test(text, "a"), "{text}");
    }
    for text in [
        "",
        "(executable (name a))",
        "(test (name b) (modules a b))",
        "(test (name a) (deps data.txt))",
        "(test (name a) (action (run %{test} -e)))",
        "(test (name a) (enabled_if false))",
        "(test (name a)) (test (name a))",
        "(test (name a)",
        "(test (name a)))",
        "(test a (name a))",
        "#| (test (name a)) |#",
        "(* -*- tuareg -*- *) (test (name a))",
        "(test (name \"a)",
    ] {
        assert!(!is_plain_test(text, "a"), "{text}");
    }
    let deep = "(".repeat(10_000);
    assert!(!is_plain_test(&deep, "a"));
}
