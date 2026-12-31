//! Tests of how a run of Python's tests is read, from what `unittest` of Python 3.15.2 and pytest
//! 9.2.0 wrote on small projects (ADR 0361, step 5), with their directories renamed to `/w`.
//!
//! Must not depend on: the file system, threads or processes.

use proptest::prelude::*;

use super::{Results, TestTool};

fn read(tool: &TestTool, text: &str) -> Results {
    let mut reader = tool.reader();
    let mut shown = String::new();
    reader.read(text, &mut |piece, _| shown.push_str(piece));
    let (results, rest) = reader.finish();
    assert_eq!(
        (shown.as_str(), rest.as_str()),
        (text, ""),
        "all of it shows"
    );
    results
}

fn counts(results: &Results) -> [usize; 4] {
    [
        results.passed,
        results.failed,
        results.ignored,
        results.early,
    ]
}

/// A failure's name, its file's line and its words.
type Told<'a> = (&'a str, Option<(&'a str, usize)>, &'a str);

fn failures(results: &Results) -> Vec<Told<'_>> {
    let of = results.failures.iter();
    of.map(|failure| {
        let place = failure
            .place
            .as_ref()
            .map(|(path, line, _)| (path.as_str(), *line));
        (failure.name.as_str(), place, failure.message.as_str())
    })
    .collect()
}

const UNITTEST: &str = r#"test_bad (tests.test_a.Adds.test_bad) ... FAIL
test_error (tests.test_a.Adds.test_error) ... ERROR
test_known (tests.test_a.Adds.test_known) ... expected failure
test_ok (tests.test_a.Adds.test_ok) ... ok
test_skip (tests.test_a.Adds.test_skip) ... skipped 'later'
test_sub (tests.test_a.Adds.test_sub) ... 
  test_sub (tests.test_a.Adds.test_sub) (i=0) ... FAIL
  test_sub (tests.test_a.Adds.test_sub) (i=2) ... FAIL
test_waits (tests.test_a.Waits.test_waits) ... FAIL

======================================================================
ERROR: test_error (tests.test_a.Adds.test_error)
----------------------------------------------------------------------
Traceback (most recent call last):
  File "/w/tests/test_a.py", line 14, in test_error
    add(1, 2)
    ~~~^^^^^^
  File "/w/tests/test_a.py", line 4, in add
    raise ValueError("no")
ValueError: no

======================================================================
FAIL: test_bad (tests.test_a.Adds.test_bad)
----------------------------------------------------------------------
Traceback (most recent call last):
  File "/w/tests/test_a.py", line 11, in test_bad
    self.assertEqual(1, 2, "sum")
    ~~~~~~~~~~~~~~~~^^^^^^^^^^^^^
AssertionError: 1 != 2 : sum

======================================================================
FAIL: test_sub (tests.test_a.Adds.test_sub) (i=0)
----------------------------------------------------------------------
Traceback (most recent call last):
  File "/w/tests/test_a.py", line 27, in test_sub
    self.assertEqual(i, 1)
    ~~~~~~~~~~~~~~~~^^^^^^
AssertionError: 0 != 1

======================================================================
FAIL: test_sub (tests.test_a.Adds.test_sub) (i=2)
----------------------------------------------------------------------
Traceback (most recent call last):
  File "/w/tests/test_a.py", line 27, in test_sub
    self.assertEqual(i, 1)
    ~~~~~~~~~~~~~~~~^^^^^^
AssertionError: 2 != 1

======================================================================
FAIL: test_waits (tests.test_a.Waits.test_waits)
----------------------------------------------------------------------
Traceback (most recent call last):
  File "/usr/lib/python3.15/asyncio/runners.py", line 128, in run
    return self._loop.run_until_complete(task)
           ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~^^^^^^
  File "/usr/lib/python3.15/asyncio/base_events.py", line 724, in run_until_complete
    return future.result()
           ~~~~~~~~~~~~~^^
  File "/w/tests/test_a.py", line 31, in test_waits
    self.assertTrue(False)
    ~~~~~~~~~~~~~~~^^^^^^^
AssertionError: False is not true

----------------------------------------------------------------------
Ran 7 tests in 0.004s

FAILED (failures=4, errors=1, skipped=1, expected failures=1)
"#;

const UNITTEST_IMPORT: &str = r#"E
======================================================================
ERROR: test_b (unittest.loader._FailedTest.test_b)
----------------------------------------------------------------------
ImportError: Failed to import test module: test_b
Traceback (most recent call last):
  File "/usr/lib/python3.15/unittest/loader.py", line 141, in loadTestsFromName
    module = __import__(module_name)
  File "/w/tests/deep/test_b.py", line 1, in <module>
    import nothing_of_this_name
ModuleNotFoundError: No module named 'nothing_of_this_name'


----------------------------------------------------------------------
Ran 1 test in 0.000s

FAILED (errors=1)
"#;

const UNITTEST_EXIT: &str = r#"test_exit (tests.test_exit.Ends.test_exit) ... 
"#;

const UNITTEST_ONE: &str = r#"test_ok (tests.test_a.Adds.test_ok) ... ok

----------------------------------------------------------------------
Ran 1 test in 0.000s

OK

"#;

const PYTEST: &str = r#"============================= test session starts ==============================
platform darwin -- Python 3.15.2, pytest-9.2.0, pluggy-1.7.0
rootdir: /w
collected 10 items

tests/test_a.py .FFEsx.FFF                                               [100%]

==================================== ERRORS ====================================
________________________ ERROR at setup of test_fixture ________________________

    @pytest.fixture
    def broken():
>       raise RuntimeError("setup")
E       RuntimeError: setup

tests/test_a.py:18: RuntimeError
=================================== FAILURES ===================================
___________________________________ test_bad ___________________________________

    def test_bad():
        left = 1
>       assert left == 2, "sum"
E       AssertionError: sum
E       assert 1 == 2

tests/test_a.py:11: AssertionError
__________________________________ test_error __________________________________

    def test_error():
>       add(1, 2)

tests/test_a.py:14: 
_ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ 

a = 1, b = 2

    def add(a, b):
>       raise ValueError("no")
E       ValueError: no

tests/test_a.py:4: ValueError
_________________________________ test_many[2] _________________________________

n = 2

    @pytest.mark.parametrize("n", [1, 2, "a b::c"])
    def test_many(n):
>       assert n == 1
E       assert 2 == 1

tests/test_a.py:33: AssertionError
______________________________ test_many[a b::c] _______________________________

n = 'a b::c'

    @pytest.mark.parametrize("n", [1, 2, "a b::c"])
    def test_many(n):
>       assert n == 1
E       AssertionError: assert 'a b::c' == 1

tests/test_a.py:33: AssertionError
________________________________ TestIn.test_in ________________________________

self = <test_a.TestIn object at 0x1>

    def test_in(self):
        print("said")
>       assert "a\nb" == "a\nc"
E       AssertionError: assert 'a\nb' == 'a\nc'
E         
E           a
E         - c
E         + b

tests/test_a.py:38: AssertionError
----------------------------- Captured stdout call -----------------------------
said
=========================== short test summary info ============================
FAILED tests/test_a.py::test_bad - AssertionError: sum
FAILED tests/test_a.py::test_error - ValueError: no
FAILED tests/test_a.py::test_many[2] - assert 2 == 1
FAILED tests/test_a.py::test_many[a b::c] - AssertionError: assert 'a b::c' == 1
FAILED tests/test_a.py::TestIn::test_in - AssertionError: assert 'a\nb' == 'a...
ERROR tests/test_a.py::test_fixture - RuntimeError: setup
========== 5 failed, 2 passed, 1 skipped, 1 xfailed, 1 error in 0.02s ==========
"#;

const PYTEST_B: &str = r#"============================= test session starts ==============================
platform darwin -- Python 3.15.2, pytest-9.2.0, pluggy-1.7.0
rootdir: /w
collected 0 items / 1 error

==================================== ERRORS ====================================
_______________________ ERROR collecting tests/test_b.py _______________________
ImportError while importing test module '/w/tests/test_b.py'.
Hint: make sure your test modules/packages have valid Python names.
Traceback:
/usr/lib/python3.15/importlib/__init__.py:88: in import_module
    return _bootstrap._gcd_import(name[level:], package, level)
           ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
tests/test_b.py:1: in <module>
    import nothing_of_this_name
E   ModuleNotFoundError: No module named 'nothing_of_this_name'
=========================== short test summary info ============================
ERROR tests/test_b.py
!!!!!!!!!!!!!!!!!!!! Interrupted: 1 error during collection !!!!!!!!!!!!!!!!!!!!
=============================== 1 error in 0.04s ===============================
"#;

/// As Windows would have it, made from the one above: this was not tried there.
#[test]
fn pytest_s_failure_is_in_the_project_s_file_on_windows_too() {
    for top in [r"C:\py\Lib\", "c:/py/Lib/", r"\\host\py\Lib\"] {
        let text = PYTEST_B
            .replace("/usr/lib/python3.15/", top)
            .replace("tests/test_b.py:1", r"tests\test_b.py:1");
        let results = read(&TestTool::Pytest, &text);
        let place = results.failures[0].place.clone();
        assert_eq!(
            place,
            Some((r"tests\test_b.py".to_owned(), 1, None)),
            "{top}"
        );
        // With none in the project's files it is the first.
        let text = text.replace(r"tests\test_b.py:1", &format!("{top}other.py:7"));
        let results = read(&TestTool::Pytest, &text);
        let place = results.failures[0].place.clone();
        assert_eq!(
            place,
            Some((format!("{top}importlib/__init__.py"), 88, None))
        );
    }
}

const PYTEST_EXIT: &str = r#"============================= test session starts ==============================
platform darwin -- Python 3.15.2, pytest-9.2.0, pluggy-1.7.0
rootdir: /w
collected 2 items

tests/test_exit.py ."#;

const PYTEST_NONE: &str = r#"============================= test session starts ==============================
platform darwin -- Python 3.15.2, pytest-9.2.0, pluggy-1.7.0
rootdir: /w
collected 0 items

============================ no tests ran in 0.01s =============================
"#;

#[test]
fn unittest_tells_each_failure_at_the_test_s_own_line() {
    let results = read(&TestTool::Unittest, UNITTEST);
    // One of several cases is one test: four of the seven failed, in five ways.
    assert_eq!(counts(&results), [2, 5, 1, 0]);
    let at = |line| Some(("/w/tests/test_a.py", line));
    let sub = "tests.test_a.Adds.test_sub";
    assert_eq!(
        failures(&results),
        [
            ("tests.test_a.Adds.test_error", at(14), "ValueError: no"),
            (
                "tests.test_a.Adds.test_bad",
                at(11),
                "AssertionError: 1 != 2 : sum"
            ),
            (&format!("{sub} (i=0)"), at(27), "AssertionError: 0 != 1"),
            (&format!("{sub} (i=2)"), at(27), "AssertionError: 2 != 1"),
            (
                "tests.test_a.Waits.test_waits",
                at(31),
                "AssertionError: False is not true"
            ),
        ]
    );
    assert_eq!(results.only, None);
}

#[test]
fn unittest_says_which_test_ran_alone_and_which_file_was_not_loaded() {
    let one = read(&TestTool::Unittest, UNITTEST_ONE);
    assert_eq!(counts(&one), [1, 0, 0, 0]);
    assert_eq!(one.only.as_deref(), Some("tests.test_a.Adds.test_ok"));

    let import = read(&TestTool::Unittest, UNITTEST_IMPORT);
    assert_eq!(counts(&import), [0, 1, 0, 0]);
    let [(name, place, words)] = failures(&import)[..] else {
        panic!("{import:?}");
    };
    assert_eq!(
        (name, place),
        ("test_b", Some(("/w/tests/deep/test_b.py", 1)))
    );
    assert_eq!(
        words,
        "ModuleNotFoundError: No module named 'nothing_of_this_name'"
    );
}

#[test]
fn pytest_tells_each_failure_at_the_test_s_own_line() {
    let results = read(&TestTool::Pytest, PYTEST);
    assert_eq!(counts(&results), [3, 6, 1, 0]);
    let at = |line| Some(("tests/test_a.py", line));
    let told = failures(&results);
    let places: Vec<_> = told
        .iter()
        .map(|(name, place, _)| (*name, *place))
        .collect();
    assert_eq!(
        places,
        [
            ("ERROR at setup of test_fixture", at(18)),
            ("test_bad", at(11)),
            ("test_error", at(14)),
            ("test_many[2]", at(33)),
            ("test_many[a b::c]", at(33)),
            ("TestIn.test_in", at(38)),
        ]
    );
    assert_eq!(told[1].2, "AssertionError: sum\nassert 1 == 2");
    assert!(told[5].2.contains("\n  - c\n  + b"), "{}", told[5].2);
}

#[test]
fn pytest_says_which_file_was_not_loaded_and_that_no_test_ran() {
    let import = read(&TestTool::Pytest, PYTEST_B);
    assert_eq!(counts(&import), [0, 1, 0, 0]);
    let words = "ModuleNotFoundError: No module named 'nothing_of_this_name'";
    assert_eq!(
        failures(&import),
        [("tests/test_b.py", Some(("tests/test_b.py", 1)), words)]
    );
    let none = read(&TestTool::Pytest, PYTEST_NONE);
    assert!(none.none_ran() && none.failures.is_empty());
}

/// A test that ends the program does so with 0, as if all had passed.
#[test]
fn a_run_that_told_no_result_ended_early() {
    for (tool, text) in [
        (TestTool::Unittest, UNITTEST_EXIT),
        (TestTool::Pytest, PYTEST_EXIT),
    ] {
        let results = read(&tool, text);
        assert_eq!(counts(&results), [0, 0, 0, 1], "{tool:?}");
        assert!(results.failures[0].early && !results.none_ran());
    }
}

/// A test may write what the tool writes, at any length.
#[test]
fn hostile_output_keeps_to_the_bounds() {
    let long = "x".repeat(200_000);
    let rule = "=".repeat(70);
    let many = format!("{rule}\nFAIL: test_{long} (a.A.test_{long})\n").repeat(3)
        + &format!("{rule}\nERROR: a (b.C.a)\n").repeat(5000)
        + &"Ran 99999999999999999999999 tests in 1s\nFAILED (failures=x, errors=99999999999)\n"
            .repeat(9);
    let blocks = format!("collected {long}\n==== FAILURES ====\n")
        + &format!(
            "____ {long} ____\nE {long}\nE\u{3000}é\nE \u{3000}é\nE \u{a0}\u{2003}\n{long}:1\n"
        )
        .repeat(3)
        + &"____ a ____\n".repeat(5000)
        + "== 18446744073709551615 failed, 9 error in 1s ==\n== = ==\n=\n_\n-\n";
    for (tool, text) in [(TestTool::Unittest, many), (TestTool::Pytest, blocks)] {
        let results = read(&tool, &text);
        assert_eq!(results.failures.len(), super::MAX_FAILURES);
        for failure in &results.failures {
            assert!(failure.message.len() <= super::MAX_MESSAGE);
            assert!(failure.name.len() <= super::MAX_NAME + 1);
        }
    }
}

/// A blank of several bytes is no part of how far the words stand in, so no cut falls inside it.
#[test]
fn pytest_s_words_keep_their_own_wide_blanks() {
    let text = "==== FAILURES ====\n____ a ____\nE       x\nE     \u{3000}あ\nE         \u{a0}y\n";
    let results = read(&TestTool::Pytest, text);
    assert_eq!(failures(&results)[0].2, "x\n\u{3000}あ\n  \u{a0}y");
}

/// What a program writes as it exits may look like the counts.
#[test]
fn what_follows_unittest_s_counts_is_none_of_them() {
    let rules = ["=".repeat(70), "-".repeat(70)];
    let after = format!(
        "OK\nFAILED (failures=3, skipped=2)\n{}\nFAIL: b (t.A.b)\n{}\nRan 9 tests in 1s\n\nOK\n",
        rules[0], rules[1]
    );
    for (text, counted) in [(UNITTEST, [2, 5, 1, 0]), (UNITTEST_ONE, [1, 0, 0, 0])] {
        let results = read(&TestTool::Unittest, &format!("{text}{after}"));
        assert_eq!(counts(&results), counted);
        assert_eq!(results.failures.len(), counted[1]);
    }
}

/// Errors are listed before failures, so the cases of one test stand apart.
#[test]
fn a_test_with_an_error_and_a_failure_among_its_cases_failed_once() {
    let [rule, line] = ["=".repeat(70), "-".repeat(70)];
    let block = |kind, test, case| {
        format!("{rule}\n{kind}: {test} (t.A.{test}) (i={case})\n{line}\nValueError: no\n\n")
    };
    let text = [
        block("ERROR", "test_a", 0),
        block("ERROR", "test_b", 0),
        block("FAIL", "test_a", 1),
        block("FAIL", "test_b", 1),
        format!("{line}\nRan 3 tests in 0.001s\n\nFAILED (failures=2, errors=2)\n"),
    ];
    let results = read(&TestTool::Unittest, &text.concat());
    assert_eq!(counts(&results), [1, 4, 0, 0]);
    assert_eq!(results.failures.len(), 4);
}

/// By the places that the output's other reader finds.
#[test]
fn each_failure_goes_to_its_line() {
    for (tool, text) in [
        (TestTool::Unittest, UNITTEST),
        (TestTool::Unittest, UNITTEST_IMPORT),
        (TestTool::Pytest, PYTEST),
        (TestTool::Pytest, PYTEST_B),
    ] {
        let to = super::node_tests::gone_to(&tool, text);
        assert!(
            !to.iter().any(|to| to.contains("nowhere")),
            "{tool:?}: {to:?}"
        );
    }
}

proptest! {
    /// Whatever a test writes, in any script, each reader goes on to the end.
    #[test]
    fn any_words_are_read(
        lines in prop::collection::vec(
            (0..10_usize, "[ \u{3000}\u{a0}\u{2003}éあ:.()=_1a-]{0,12}"),
            0..40,
        ),
    ) {
        let rules = ["=".repeat(70), "-".repeat(70)];
        let starts = ["E", "E ", "E      ", "FAIL: a (t.A.", "  File \"", "Ran 1 test in ", "FAILED ("];
        let mut text = String::from("==== FAILURES ====\n____ a ____\n");
        for (kind, words) in lines {
            match kind {
                0 | 1 => text += &rules[kind],
                2 => text += &format!("____ {words} ____"),
                _ => text += &format!("{}{words}", starts[kind - 3]),
            }
            text.push('\n');
        }
        for tool in [TestTool::Unittest, TestTool::Pytest] {
            read(&tool, &text);
        }
    }
}

/// What is read for one tool's calls takes no more, and no less, from another's output.
#[test]
fn the_places_of_the_whole_output_are_these() {
    let all: &[(&str, &[&str])] = &[
        (
            UNITTEST,
            &[
                "/w/tests/test_a.py:14",
                "/w/tests/test_a.py:4",
                "/w/tests/test_a.py:11",
                "/w/tests/test_a.py:27",
                "/w/tests/test_a.py:27",
                "/usr/lib/python3.15/asyncio/runners.py:128",
                "/usr/lib/python3.15/asyncio/base_events.py:724",
                "/w/tests/test_a.py:31",
            ],
        ),
        (
            UNITTEST_IMPORT,
            &[
                "/usr/lib/python3.15/unittest/loader.py:141",
                "/w/tests/deep/test_b.py:1",
            ],
        ),
        (UNITTEST_EXIT, &[]),
        (UNITTEST_ONE, &[]),
        (
            PYTEST,
            &[
                "tests/test_a.py:18",
                "tests/test_a.py:11",
                "tests/test_a.py:14",
                "tests/test_a.py:4",
                "tests/test_a.py:33",
                "tests/test_a.py:33",
                "tests/test_a.py:38",
            ],
        ),
        (
            PYTEST_B,
            &[
                "/usr/lib/python3.15/importlib/__init__.py:88",
                "tests/test_b.py:1",
            ],
        ),
        (PYTEST_EXIT, &[]),
        (PYTEST_NONE, &[]),
    ];
    for (text, places) in all {
        assert_eq!(super::node_tests::places(text), *places);
    }
}
