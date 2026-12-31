//! Tests of what a run of tests did, as read from what cargo 1.96.0 and Go 1.27.1 wrote on small
//! projects (ADR 0361, step 4), and from hostile output.
//!
//! Must not depend on: the file system, threads or processes.

use std::fmt::Write;
use std::time::{Duration, Instant};

use proptest::prelude::*;

use super::{MAX_FAILURES, MAX_MESSAGE, Reader, Results, TestTool};

const CARGO: &str = "\
\x20    Running unittests src/lib.rs (target/debug/deps/a_pkg-30965865c73c839d)

running 6 tests
test tests::slow ... ignored, slow
test tests::no_panic - should panic ... FAILED
test tests::adds_more ... ok
test b::tests::deep ... ok
test tests::result ... FAILED
test tests::adds ... FAILED

failures:

---- tests::no_panic stdout ----
note: test did not panic as expected at a/src/lib.rs:13:8
---- tests::result stdout ----
Error: \"bad\"

---- tests::adds stdout ----
said before

thread 'tests::adds' (62014522) panicked at a/src/lib.rs:5:17:
assertion `left == right` failed: sum
  left: 1
 right: 2
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace


failures:
    tests::adds
    tests::no_panic
    tests::result

test result: FAILED. 2 passed; 3 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.00s

error: test failed, to rerun pass `--lib`
\x20    Running tests/whole.rs (target/debug/deps/whole-28d55d4cf17883c9)

running 1 test
test it ... FAILED

failures:

---- it stdout ----

thread 'it' (62015173) panicked at a/tests/whole.rs:2:11:
two
lines
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace


failures:
    it

test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

error: test failed, to rerun pass `--test whole`
";

/// What `go test -json ./...` wrote, without the times: a test in a test that failed, one that failed
/// itself, words in colour, words that look like an event, and a program that a test ended.
const GO: &str = include_str!("go.jsonl");

fn go_tool() -> TestTool {
    TestTool::Go {
        at: "/w".into(),
        module: "ex.com/m".into(),
    }
}

/// Reads `text`, and gives what is to show.
fn read(reader: &mut Reader, text: &str) -> String {
    let mut shown = String::new();
    reader.read(text, &mut |piece, _| shown.push_str(piece));
    shown
}

fn cargo(text: &str) -> Results {
    let mut reader = TestTool::Cargo.reader();
    assert_eq!(read(&mut reader, text), text);
    reader.finish().0
}

fn go(text: &str) -> (Results, String) {
    let mut reader = go_tool().reader();
    let mut shown = read(&mut reader, text);
    let (results, rest) = reader.finish();
    shown.push_str(&rest);
    (results, shown)
}

/// Each failure's program or package, name, words and place, as one text.
fn failures(results: &Results) -> Vec<String> {
    (results.failures.iter())
        .map(|failure| {
            let place = failure.place.as_ref().map(|(path, line, column)| {
                let column = column.map_or(String::new(), |column| format!(":{column}"));
                format!("{path}:{line}{column}")
            });
            let place = place.unwrap_or_default();
            format!(
                "{}|{}|{}|{place}",
                failure.of, failure.name, failure.message
            )
        })
        .collect()
}

#[test]
fn cargo_s_text_tells_the_counts_and_each_failure() {
    let results = cargo(CARGO);
    assert_eq!((results.passed, results.failed, results.ignored), (2, 4, 1));
    assert_eq!(
        failures(&results),
        [
            "src/lib.rs (a_pkg)|tests::no_panic|test did not panic as expected|a/src/lib.rs:13:8",
            "src/lib.rs (a_pkg)|tests::result|Error: \"bad\"|",
            "src/lib.rs (a_pkg)|tests::adds|assertion `left == right` failed: sum\n  left: 1\n right: 2|a/src/lib.rs:5:17",
            "tests/whole.rs|it|two\nlines|a/tests/whole.rs:2:11",
        ]
    );
    assert_eq!(results.only, None);
}

#[test]
fn one_test_alone_is_named_and_none_is_said() {
    let ended = "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out\n";
    let results = cargo(&format!(
        "running 1 test\ntest tests::adds ... ok\n\n{ended}"
    ));
    assert_eq!(results.only.as_deref(), Some("tests::adds"));
    assert!(!results.none_ran());
    let none = "test slow ... ignored, slow\n\ntest result: ok. 0 passed; 0 failed; 1 ignored\n";
    assert!(cargo(none).none_ran() && cargo(none).ignored == 1);
    assert!(cargo("error: no library targets found in package `c`\n").none_ran());
}

/// What cargo 1.96.0 wrote for `--workspace --no-fail-fast`: a failed test, a test that aborted, and one
/// that called `exit(0)`, which cargo takes as passed.
const EARLY: &str = "\
\x20    Running unittests src/lib.rs (target/debug/deps/a-42583058014c561e)

running 2 tests
test ok ... ok
test adds ... FAILED

failures:

---- adds stdout ----

thread 'adds' (70733223) panicked at a/src/lib.rs:4:11:
assertion `left == right` failed
  left: 1
 right: 2
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace


failures:
    adds

test result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

error: test failed, to rerun pass `-p a --lib`
     Running tests/whole.rs (target/debug/deps/whole-b964e2e70abe094f)

running 2 tests
error: test failed, to rerun pass `-p a --test whole`

Caused by:
  process didn't exit successfully: `/w/target/debug/deps/whole-b964e2e70abe094f` (signal: 6, SIGABRT: process abort signal)
     Running unittests src/lib.rs (target/debug/deps/c-1c144a1dd63b9586)

running 1 test
   Doc-tests a

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

";

#[test]
fn a_program_with_no_result_of_its_tests_ended_early() {
    let results = cargo(EARLY);
    assert_eq!((results.passed, results.failed, results.early), (1, 1, 2));
    let words = "assertion `left == right` failed\n  left: 1\n right: 2";
    let told = [
        format!("src/lib.rs (a)|adds|{words}|a/src/lib.rs:4:11"),
        "|tests/whole.rs|signal: 6, SIGABRT: process abort signal\n\
         2 tests were to run, 0 told a result|"
            .to_owned(),
        "|src/lib.rs (c)|1 test was to run, 0 told a result|".to_owned(),
    ];
    assert_eq!(failures(&results), told);
    let lines: Vec<&str> = (results.failures.iter())
        .map(|failure| failure.line.as_str())
        .collect();
    let binary = "Running tests/whole.rs (target/debug/deps/whole-b964e2e70abe094f)";
    assert_eq!(lines[..2], ["---- adds ", binary]);
    assert!(lines.iter().all(|line| EARLY.contains(line)));
    // The last one of all, and doc tests.
    let results = cargo("   Doc-tests a\n\nrunning 3 tests\ntest a.rs - x (line 1) ... ok\n");
    assert_eq!(
        failures(&results),
        ["|the doc tests of a|3 tests were to run, 1 told a result|"]
    );
    assert_eq!(results.early, 1);
}

/// Neither a list of tests, nor a harness of the project's own, nor a test that writes the line itself
/// before its program's result.
#[test]
fn no_other_program_is_taken_for_one_that_ended_early() {
    let running = "     Running tests/own.rs (target/debug/deps/own-1)\n";
    let result = "test result: ok. 1 passed; 0 failed; 0 ignored\n";
    for text in [
        "a::adds: test\na::sums: test\n\n2 tests, 0 benchmarks\n".to_owned(),
        "all of my checks passed\n".to_owned(),
        "running all tests\nrunning  tests\nrunning 3 tests of mine\n".to_owned(),
        format!("\nrunning 1 test\nrunning 3 tests\ntest a ... ok\n\n{result}"),
        format!("\nrunning 1 test\n\n{result}\nrunning 2 tests\n\n{result}"),
    ] {
        let results = cargo(&format!(
            "{running}{text}{running}\nrunning 1 test\n\n{result}"
        ));
        assert_eq!((results.early, results.failures.len()), (0, 0), "{text}");
    }
}

#[test]
fn what_a_test_wrote_in_its_block_is_no_other_result() {
    let text = "failures:\n\n---- a stdout ----\ntest b ... ok\ntest result: ok. 9 passed; 0 failed\n\
                \x20    Running other (x)\nthread 'worker' (1) panicked at w.rs:1:2:\noh\n\
                thread 'a' (2) panicked at a.rs:3:4:\nwhy\nthread 'a' (2) panicked at c.rs:5:6:\n\n\
                failures:\n    a\n\ntest result: FAILED. 0 passed; 1 failed; 0 ignored\n";
    let results = cargo(text);
    assert_eq!((results.passed, results.failed), (0, 1));
    let words = "why\nthread 'a' (2) panicked at c.rs:5:6:";
    assert_eq!(failures(&results), [format!("|a|{words}|a.rs:3:4")]);
}

#[test]
fn go_s_events_tell_the_innermost_failures_in_their_package_s_directory() {
    let (results, shown) = go(GO);
    // `TestAdd` and `TestOwn` have tests in them: the first failed by one, the second by itself.
    assert_eq!((results.passed, results.failed, results.ignored), (2, 3, 1));
    assert!(!results.none_ran());
    let fake = "no line end{\"Action\":\"pass\",\"Test\":\"Fake\"}";
    assert_eq!(
        failures(&results),
        [
            "|ex.com/m/gone||".to_owned(),
            "ex.com/m/sub|TestAdd/one_two|    s_test.go:6: got 1\n        and more|/w/sub/s_test.go:6"
                .to_owned(),
            "ex.com/m/sub|TestOwn|    s_test.go:9: red|/w/sub/s_test.go:9".to_owned(),
            format!("ex.com/m/sub|TestPrints|{fake}|"),
        ]
    );
    // The text alone, and no control character out of the JSON.
    assert!(shown.contains("\n    s_test.go:9: red\n"), "{shown}");
    assert!(!shown.contains(|c: char| c.is_control() && c != '\n' && c != '\t'));
    assert!(!shown.contains("\"Package\""));
}

/// A failure's line names its file alone, so what shows goes with the directory it is in.
#[test]
fn go_s_words_go_with_their_package_s_directory() {
    let mut told = Vec::new();
    let mut reader = go_tool().reader();
    reader.read(GO, &mut |piece, at| {
        if piece.contains("s_test.go") {
            told.push(at.map(ToString::to_string));
        }
    });
    assert_eq!(told, vec![Some("/w/sub".to_owned()); 3]);
}

#[test]
fn go_s_build_errors_and_panics_are_told() {
    let text = r##"{"ImportPath":"ex.com/m/sub","Action":"build-output","Output":"# ex.com/m/sub\n"}
{"ImportPath":"ex.com/m/sub","Action":"build-output","Output":"sub/x.go:2:23: cannot use\n"}
{"ImportPath":"ex.com/m/sub","Action":"build-fail"}
{"Action":"output","Package":"ex.com/m/sub","Output":"FAIL\tex.com/m/sub [build failed]\n"}
{"Action":"fail","Package":"ex.com/m/sub","Elapsed":0,"FailedBuild":"ex.com/m/sub"}
flag provided but not defined: -x
{"Action":"run","Package":"ex.com/m","Test":"TestP"}
{"Action":"output","Package":"ex.com/m","Test":"TestP","Output":"panic: oh\n"}
{"Action":"output","Package":"ex.com/m","Test":"TestP","Output":"\t/go/src/testing/testing.go:2123 +0x1a0\n"}
{"Action":"output","Package":"ex.com/m","Test":"TestP","Output":"\t/w/p_test.go:9 +0x34\n"}
{"Action":"fail","Package":"ex.com/m","Test":"TestP"}
{"Action":"fail","Package":"ex.com/m"}
"##;
    let (results, shown) = go(text);
    assert_eq!((results.failed, results.unbuilt, results.early), (1, 1, 0));
    let words = "panic: oh\n\t/go/src/testing/testing.go:2123 +0x1a0\n\t/w/p_test.go:9 +0x34";
    let expected = format!("ex.com/m|TestP|{words}|/w/p_test.go:9");
    assert_eq!(failures(&results), [expected], "a build has no test");
    assert_eq!(results.only.as_deref(), Some("TestP"));
    assert!(shown.starts_with("# ex.com/m/sub\nsub/x.go:2:23: cannot use\n"));
    assert!(shown.contains("\nflag provided but not defined: -x\n"));
}

/// 8 MiB of each, as a test may write: read in time that grows with it, and kept within the bounds.
#[test]
fn output_without_end_is_read_within_the_bounds() {
    const BYTES: usize = 8 * 1024 * 1024;
    let many = |line: &dyn Fn(usize) -> String| {
        let mut text = String::new();
        for at in 0.. {
            if text.len() >= BYTES {
                break;
            }
            writeln!(text, "{}", line(at)).unwrap();
        }
        text
    };
    let event = |action: &str, test: &str, output: &str| {
        serde_json::json!({"Action": action, "Package": "ex.com/m", "Test": test, "Output": output})
            .to_string()
    };
    let deep = "a/".repeat(500);
    let outputs = [
        format!(
            "failures:\n{}",
            many(&|at| format!("---- t{at} stdout ----"))
        ),
        format!(
            "failures:\n---- t stdout ----\n{}",
            many(&|_| "thread 't' panicked at a:1".into())
        ),
        many(&|_| "test result: ok. 18446744073709551615 passed; 1 failed;".into()),
        "test ".repeat(BYTES / 5),
        many(&|at| event("run", &format!("T{at}/x"), "")),
        many(&|at| event("output", &format!("T{at}"), "x:1:")),
        many(&|at| event("fail", &format!("{deep}{at}"), "")),
        many(&|_| event("output", "T", "no end")),
        many(&|_| "{\"Action\":[[[[".into()),
        "{".repeat(BYTES),
        "[".repeat(BYTES),
    ];
    for text in outputs {
        let started = Instant::now();
        for (results, shown) in [(cargo(&text), String::new()), go(&text)] {
            assert!(results.failures.len() <= MAX_FAILURES);
            assert!(shown.len() <= text.len() * 2);
            let most = |failure: &super::Failure| failure.message.len() <= MAX_MESSAGE;
            assert!(results.failures.iter().all(most));
        }
        let took = started.elapsed();
        assert!(
            took < Duration::from_secs(30),
            "{took:?}: {:?}",
            &text[..40]
        );
    }
}

proptest! {
    /// Any lines are read, and as many at a time as they come.
    #[test]
    fn any_lines_are_read_however_they_are_cut(
        picks in prop::collection::vec((0..12_usize, "\\PC{0,12}"), 0..40), at in 0..40_usize,
    ) {
        let forms = ["failures:", "---- X stdout ----", "test X ... ok", "test result: X", "X",
            "thread 'X' panicked at X:1:", "     Running X (", "running 2 tests", "note: test did not panic as expected at X"];
        let line = |(form, text): &(usize, String)| match form {
            0..8 => forms[*form].replace('X', text),
            form => {
                let action = ["run", "output", "pass", "fail"][form - 8];
                serde_json::json!({"Action": action, "Package": "ex.com/m", "Test": text,
                    "Output": text}).to_string()
            }
        };
        let lines: Vec<String> = picks.iter().map(|pick| line(pick) + "\n").collect();
        let (first, second) = lines.split_at(at.min(lines.len()));
        for tool in [TestTool::Cargo, go_tool()] {
            let (mut whole, mut parts) = (tool.reader(), tool.reader());
            let shown = read(&mut whole, &lines.concat());
            let cut = read(&mut parts, &first.concat()) + &read(&mut parts, &second.concat());
            prop_assert_eq!(shown, cut);
            prop_assert_eq!(whole.finish(), parts.finish());
        }
    }
}

/// What is read for one tool's calls takes no more, and no less, from another's output.
#[test]
fn the_places_of_the_whole_output_are_these() {
    let all: &[(&str, &[&str])] = &[
        (
            CARGO,
            &["a/src/lib.rs:13", "a/src/lib.rs:5", "a/tests/whole.rs:2"],
        ),
        (GO, &["s_test.go:6", "s_test.go:9", "s_test.go:11"]),
        (EARLY, &["a/src/lib.rs:4"]),
    ];
    for (text, places) in all {
        assert_eq!(super::node_tests::places(text), *places);
    }
}

#[test]
fn a_path_from_the_top_is_told_by_its_text() {
    for path in ["/w/a.py", r"C:\w\a.py", "c:/w/a.py", r"\\host\w\a.py"] {
        assert!(super::is_from_the_top(path), "{path}");
    }
    for path in [
        "",
        "a.py",
        "C:",
        "C:a.py",
        "é:/a.py",
        r"tests\a.py",
        "./a.py",
    ] {
        assert!(!super::is_from_the_top(path), "{path}");
    }
}
