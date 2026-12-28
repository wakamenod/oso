//! Tests of how a run of Ruby's tests is read, from what rspec 3.13, and the minitest and test-unit of
//! Ruby 4.0 wrote on small projects (ADR 0361, step 5).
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

/// Each failure's name, its file and line, and its words.
fn told(results: &Results) -> Vec<(String, String, String)> {
    (results.failures.iter())
        .map(|of| {
            let place = of.place.as_ref();
            let place = place.map_or(String::new(), |(path, line, _)| format!("{path}:{line}"));
            (of.name.clone(), place, of.message.clone())
        })
        .collect()
}

fn failed(name: &str, place: &str, words: &str) -> (String, String, String) {
    (name.into(), place.into(), words.into())
}

const RSPEC: &str = r##".FF**.F

Pending: (Failures listed here are expected and do not affect your suite's status)

  1) Sum when odd is later
     # Not yet implemented
     # ./spec/a_spec.rb:12

  2) Sum when odd is skipped
     # Temporarily skipped with xit
     # ./spec/a_spec.rb:13

Failures:

  1) Sum adds badly
     Failure/Error: expect(1).to eq(2)

       expected: 2
            got: 1

       (compared using ==)
     # ./spec/a_spec.rb:6:in 'block (2 levels) in <top (required)>'

  2) Sum when odd raises
     Failure/Error: raise "no"

     RuntimeError:
       no
     # ./spec/a_spec.rb:10:in 'block (3 levels) in <top (required)>'

  3) Sum when odd each 2
     Failure/Error: [1, 2].each { |n| it("each #{n}") { expect(n).to eq(1) } }

       expected: 1
            got: 2

       (compared using ==)
     # ./spec/a_spec.rb:14:in 'block (4 levels) in <top (required)>'

Finished in 0.00642 seconds (files took 0.04392 seconds to load)
7 examples, 3 failures, 2 pending

Failed examples:

rspec ./spec/a_spec.rb:5 # Sum adds badly
rspec ./spec/a_spec.rb:9 # Sum when odd raises
rspec './spec/a_spec.rb[1:3:5]' # Sum when odd each 2

"##;

const RSPEC_BAD: &str = r##"
An error occurred while loading ./spec/bad_spec.rb.
Failure/Error: nothing_of_this_name

NameError:
  undefined local variable or method 'nothing_of_this_name' for main
# ./spec/bad_spec.rb:1:in '<top (required)>'
No examples found.


Finished in 0.00001 seconds (files took 0.02016 seconds to load)
0 examples, 0 failures, 1 error occurred outside of examples

"##;

const MINITEST: &str = r##"Run options: -v --seed 8659

# Running:

ATest#test_error = 0.00 s = E
ATest#test_skip = 0.00 s = S
ATest#test_bad = 0.00 s = F
ATest#test_ok = 0.00 s = .

Finished in 0.001486s, 2691.7901 runs/s, 1345.8950 assertions/s.

  1) Error:
ATest#test_error:
RuntimeError: no
    test/a_test.rb:8:in 'ATest#test_error'

  2) Skipped:
ATest#test_skip [test/a_test.rb:10]:
later

  3) Failure:
ATest#test_bad [test/a_test.rb:5]:
Expected: 1
  Actual: 2

4 runs, 2 assertions, 1 failures, 1 errors, 1 skips
"##;

const RAKE: &str = r##"Run options: --seed 2397

# Running:

.F...F

Finished in 0.000677s, 8862.6292 runs/s, 8862.6292 assertions/s.

  1) Failure:
Sum#test_0001_adds two (now) [test/b_test.rb:14]:
Expected: 2
  Actual: 1

  2) Failure:
CTest#test_a [test/b_test.rb:10]:
Expected: 1
  Actual: 2

6 runs, 6 assertions, 2 failures, 0 errors, 0 skips
rake aborted!
Command failed with status (1)

Tasks: TOP => test
(See full trace by running task with --trace)
"##;

const UNIT: &str = r##"Loaded suite test/t_test
Started
F
===============================================================================
Failure: test_a(TTest)
test/t_test.rb:3:in 'TTest#test_a'
     1: require "test/unit"
     2: class TTest < Test::Unit::TestCase
  => 3:  def test_a; assert_equal 1, 2; end
     4:  def test_b; assert true; end
     5: end
<1> expected but was
<2>
===============================================================================
Finished in 0.00755 seconds.
-------------------------------------------------------------------------------
1 tests, 1 assertions, 1 failures, 0 errors, 0 pendings, 0 omissions, 0 notifications
0% passed
-------------------------------------------------------------------------------
132.45 tests/s, 132.45 assertions/s
"##;

const LOAD: &str = r##"test/l_test.rb:2:in '<main>': undefined local variable or method 'nothing_here' for main (NameError)

nothing_here
^^^^^^^^^^^^
"##;

const NONE: &str = r##"Nothing ran for filter: test_nope

Did you mean?  test_ok
Run options: -n test_nope --seed 37629

# Running:



Finished in 0.000377s, 0.0000 runs/s, 0.0000 assertions/s.

0 runs, 0 assertions, 0 failures, 0 errors, 0 skips
"##;

#[test]
fn rspec_s_failures_have_the_example_s_own_line() {
    let results = read(&TestTool::Rspec, RSPEC);
    assert_eq!(counts(&results), [2, 3, 2, 0]);
    let compared = |line, a, b| {
        format!(
            "Failure/Error: {line}\n\n  expected: {a}\n       got: {b}\n\n  (compared using ==)"
        )
    };
    let each = r##"[1, 2].each { |n| it("each #{n}") { expect(n).to eq(1) } }"##;
    let raised = "Failure/Error: raise \"no\"\n\nRuntimeError:\n  no";
    assert_eq!(
        told(&results),
        [
            failed(
                "Sum adds badly",
                "./spec/a_spec.rb:6",
                &compared("expect(1).to eq(2)", 2, 1)
            ),
            failed("Sum when odd raises", "./spec/a_spec.rb:10", raised),
            failed(
                "Sum when odd each 2",
                "./spec/a_spec.rb:14",
                &compared(each, 1, 2)
            ),
        ]
    );
    let bad = read(&TestTool::Rspec, RSPEC_BAD);
    assert_eq!(counts(&bad), [0, 1, 0, 0]);
    let (name, place, words) = &told(&bad)[0];
    assert_eq!(
        (name.as_str(), place.as_str()),
        ("./spec/bad_spec.rb", "./spec/bad_spec.rb:1")
    );
    assert!(words.contains("undefined local variable"), "{words}");
}

/// The first call told may be in a helper.
#[test]
fn a_failure_in_a_helper_has_the_test_s_own_line() {
    let spec = "Failures:\n\n  1) A b\n     Failure/Error: x\n     # ./lib/a.rb:3:in 'x'\n     # ./spec/a_spec.rb:9:in 'block'\n     # ./spec/b_spec.rb:7:in 'y'\n\n1 example, 1 failure\n";
    assert_eq!(
        told(&read(&TestTool::Rspec, spec))[0].1,
        "./spec/a_spec.rb:9"
    );
    let test = "# Running:\n\n  1) Error:\nATest#test_a:\nRuntimeError: no\n    lib/a.rb:3:in 'x'\n    test/a_test.rb:9:in 'ATest#test_a'\n\n1 runs, 0 assertions, 0 failures, 1 errors, 0 skips\n";
    assert_eq!(
        told(&read(&TestTool::Minitest, test))[0].1,
        "test/a_test.rb:9"
    );
}

#[test]
fn minitest_s_failures_have_their_place_and_words() {
    let results = read(&TestTool::Minitest, MINITEST);
    assert_eq!(counts(&results), [1, 2, 1, 0]);
    assert_eq!(
        told(&results),
        [
            failed("ATest#test_error", "test/a_test.rb:8", "RuntimeError: no"),
            failed(
                "ATest#test_bad",
                "test/a_test.rb:5",
                "Expected: 1\n  Actual: 2"
            ),
        ]
    );
    let rake = read(&TestTool::Minitest, RAKE);
    assert_eq!(counts(&rake), [4, 2, 0, 0]);
    assert_eq!(rake.failures[0].name, "Sum#test_0001_adds two (now)");
    // `rake` ran two programs.
    let both = read(&TestTool::Minitest, &format!("{MINITEST}{RAKE}"));
    assert_eq!((counts(&both), both.failures.len()), ([5, 4, 1, 0], 4));
}

#[test]
fn test_unit_s_failure_has_its_place_and_words() {
    let results = read(&TestTool::Minitest, UNIT);
    assert_eq!(counts(&results), [0, 1, 0, 0]);
    let words = "<1> expected but was\n<2>";
    assert_eq!(
        told(&results),
        [failed("test_a(TTest)", "test/t_test.rb:3", words)]
    );
}

#[test]
fn a_program_that_told_no_counts_did_not_pass() {
    for (tool, text) in [
        (TestTool::Rspec, ""),
        (TestTool::Minitest, LOAD),
        (TestTool::Minitest, NONE),
    ] {
        assert!(read(&tool, text).none_ran(), "{tool:?}");
    }
    let results = read(
        &TestTool::Minitest,
        "Run options: --seed 1\n\n# Running:\n\n..\n",
    );
    assert_eq!(counts(&results), [0, 0, 0, 1]);
    assert!(results.failures[0].early);
}

/// By the places that the output's other reader finds.
#[test]
fn each_failure_goes_to_its_line() {
    for (tool, text) in [
        (TestTool::Rspec, RSPEC),
        (TestTool::Rspec, RSPEC_BAD),
        (TestTool::Minitest, MINITEST),
        (TestTool::Minitest, RAKE),
        (TestTool::Minitest, UNIT),
    ] {
        let to = super::node_tests::gone_to(&tool, text);
        assert!(
            !to.iter().any(|to| to.contains("nowhere")),
            "{tool:?}: {to:?}"
        );
    }
}

proptest! {
    /// Whatever a test writes, in any script, each reader goes on to the end, within the bounds.
    #[test]
    fn any_words_are_read(
        lines in prop::collection::vec(
            (0..14_usize, "[ \u{3000}\u{a0}éあ:.()=#\\[\\]_1a,-]{0,12}"),
            0..40,
        ),
    ) {
        let rule = "=".repeat(79);
        let starts = [
            "", "     ", "     # ", "  1) ", "  2) Failure:", "Failures:", "Failure: a(", "    a.rb:1:in ",
            "A#test_a [", "1 runs, 1 assertions, ", "2 examples, ", "An error occurred while loading ",
            "# Running:", rule.as_str(),
        ];
        let mut text = String::from("Failures:\n");
        for (kind, words) in lines {
            text += starts[kind];
            text += &words;
            text.push('\n');
        }
        for tool in [TestTool::Rspec, TestTool::Minitest] {
            read(&tool, &text);
        }
    }
}

#[test]
fn endless_failures_keep_to_the_bounds() {
    let long = "あ".repeat(3_000);
    let spec = String::from("Failures:\n") + &format!("  1) {long}\n     {long}\n").repeat(1500);
    let test = format!("  1) Failure:\n{long} [{long}:1]:\n{long}\n").repeat(1500);
    for (tool, text) in [(TestTool::Rspec, spec), (TestTool::Minitest, test)] {
        let results = read(&tool, &text);
        assert_eq!(results.failures.len(), super::MAX_FAILURES);
        let bounded = |of: &super::Failure| {
            of.name.len() <= super::MAX_NAME && of.message.len() <= super::MAX_MESSAGE
        };
        assert!(results.failures.iter().all(bounded));
    }
}

/// What is read for one tool's calls takes no more, and no less, from another's output.
#[test]
fn the_places_of_the_whole_output_are_these() {
    let all: &[(&str, &[&str])] = &[
        (
            RSPEC,
            &[
                "./spec/a_spec.rb:12",
                "./spec/a_spec.rb:13",
                "./spec/a_spec.rb:6",
                "./spec/a_spec.rb:10",
                "./spec/a_spec.rb:14",
                "./spec/a_spec.rb:5",
                "./spec/a_spec.rb:9",
            ],
        ),
        (RSPEC_BAD, &["./spec/bad_spec.rb:1"]),
        (
            MINITEST,
            &["test/a_test.rb:8", "test/a_test.rb:10", "test/a_test.rb:5"],
        ),
        (RAKE, &["test/b_test.rb:14", "test/b_test.rb:10"]),
        (UNIT, &["test/t_test.rb:3"]),
        (LOAD, &["test/l_test.rb:2"]),
        (NONE, &[]),
    ];
    for (text, places) in all {
        assert_eq!(super::node_tests::places(text), *places);
    }
}
