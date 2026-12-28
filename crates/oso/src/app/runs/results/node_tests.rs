//! Tests of how a run of Node's own runner is read, from what Node 26.5 wrote on small projects (ADR
//! 0361, step 5).
//!
//! Must not depend on: the file system, threads or processes.

use std::path::MAIN_SEPARATOR_STR;
use std::time::Duration;

use oso_core::editor::{RunPlace, RunText};
use proptest::prelude::*;

use super::{MAX_FAILURES, MAX_MESSAGE, MAX_NAME, Results, TestTool};

fn read(file: Option<&str>, text: &str) -> Results {
    let file = file.map(str::to_owned);
    let mut reader = TestTool::Node { file }.reader();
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

fn counts(results: &Results) -> [usize; 3] {
    [results.passed, results.failed, results.ignored]
}

/// Each failure's name, its place and its words.
fn told(results: &Results) -> Vec<(&str, String, &str)> {
    (results.failures.iter())
        .map(|of| {
            let (path, line, column) = of.place.as_ref().unwrap();
            let place = format!("{path}:{line}:{}", column.unwrap());
            (of.name.as_str(), place, of.message.as_str())
        })
        .collect()
}

const FILE: &str = r#"✔ adds (0.427541ms)
✖ adds badly (x) (0.536958ms)
▶ outer
  ✖ throws (0.129125ms)
  ﹣ later (0.051041ms) # SKIP
  ✔ todo (0.052667ms) # TODO
✖ outer (0.473292ms)
ℹ tests 5
ℹ suites 1
ℹ pass 1
ℹ fail 2
ℹ cancelled 0
ℹ skipped 1
ℹ todo 1
ℹ duration_ms 53.32475

✖ failing tests:

test at a.test.js:4:1
✖ adds badly (x) (0.536958ms)
  AssertionError [ERR_ASSERTION]: Expected values to be strictly equal:
  
  1 !== 2
  
      at TestContext.<anonymous> (/w/a.test.js:5:10)
      at Test.runInAsyncScope (node:async_hooks:226:14)
      at Test.run (node:internal/test_runner/test:1382:25)
      at Test.processPendingSubtests (node:internal/test_runner/test:960:18)
      at Test.postRun (node:internal/test_runner/test:1522:19)
      at Test.run (node:internal/test_runner/test:1447:12)
      at async startSubtestAfterBootstrap (node:internal/test_runner/harness:387:3) {
    generatedMessage: true,
    code: 'ERR_ASSERTION',
    actual: 1,
    expected: 2,
    operator: 'strictEqual',
    diff: 'simple'
  }

test at a.test.js:8:3
✖ throws (0.129125ms)
  Error: no
      at TestContext.<anonymous> (/w/a.test.js:8:30)
      at Test.runInAsyncScope (node:async_hooks:226:14)
      at Test.run (node:internal/test_runner/test:1382:25)
      at Test.start (node:internal/test_runner/test:1242:17)
      at node:internal/test_runner/test:1867:71
      at node:internal/per_context/primordials:504:82
      at new Promise (<anonymous>)
      at new SafePromise (node:internal/per_context/primordials:478:3)
      at node:internal/per_context/primordials:504:9
      at Array.map (<anonymous>)
"#;

const SUB: &str = r#"▶ a
  ▶ b
    ✔ c (0.437167ms)
    ✖ cc (0.100458ms)
  ✖ b (1.204542ms)
✖ a (1.661125ms)
▶ x
  ✔ c (0.099083ms)
✔ x (0.651209ms)
▶ p
  ✖ q (0.109792ms)
✖ p (0.285042ms)
ℹ tests 5
ℹ suites 3
ℹ pass 2
ℹ fail 3
ℹ cancelled 0
ℹ skipped 0
ℹ todo 0
ℹ duration_ms 77.33825

✖ failing tests:

test at sub/n.test.js:2:52
✖ cc (0.100458ms)
  1

test at sub/n.test.js:4:32
✖ q (0.109792ms)
  Error: two
  lines
      at TestContext.<anonymous> (/w/sub/n.test.js:4:56)
      at Test.runInAsyncScope (node:async_hooks:226:14)
      at Test.run (node:internal/test_runner/test:1382:25)
      at Test.start (node:internal/test_runner/test:1242:17)
      at TestContext.test (node:internal/test_runner/test:394:20)
      at TestContext.<anonymous> (/w/sub/n.test.js:4:32)
      at Test.runInAsyncScope (node:async_hooks:226:14)
      at Test.run (node:internal/test_runner/test:1382:25)
      at Test.processPendingSubtests (node:internal/test_runner/test:960:18)
      at Suite.postRun (node:internal/test_runner/test:1522:19)
"#;

const TS: &str = r#"(node:44903) [MODULE_TYPELESS_PACKAGE_JSON] Warning: Module type of file:///w/t.test.ts is not specified and it doesn't parse as CommonJS.
Reparsing as ES module because module syntax was detected. This incurs a performance overhead.
To eliminate this warning, add "type": "module" to /w/package.json.
(Use `node --trace-warnings ...` to show where the warning was created)
✖ typed (0.839375ms)
ℹ tests 1
ℹ suites 0
ℹ pass 0
ℹ fail 1
ℹ cancelled 0
ℹ skipped 0
ℹ todo 0
ℹ duration_ms 122.857792

✖ failing tests:

test at t.test.ts:3:1
✖ typed (0.839375ms)
  AssertionError [ERR_ASSERTION]: 1 == 2
      at TestContext.<anonymous> (file:///w/t.test.ts:3:30)
      at Test.runInAsyncScope (node:async_hooks:226:14)
      at Test.run (node:internal/test_runner/test:1382:25)
      at Test.start (node:internal/test_runner/test:1242:17)
      at startSubtestAfterBootstrap (node:internal/test_runner/harness:387:17)
      at process.processTicksAndRejections (node:internal/process/task_queues:104:5) {
    generatedMessage: true,
    code: 'ERR_ASSERTION',
    actual: 1,
    expected: 2,
    operator: '==',
    diff: 'simple'
  }
"#;

const THREE: &str = r#"/w/bad.test.js:1
syntax error here
       ^^^^^

SyntaxError: Unexpected identifier 'error'
    at wrapSafe (node:internal/modules/cjs/loader:1866:18)
    at Module._compile (node:internal/modules/cjs/loader:1908:20)
    at Object..js (node:internal/modules/cjs/loader:2074:10)
    at Module.load (node:internal/modules/cjs/loader:1656:32)
    at Module._load (node:internal/modules/cjs/loader:1448:12)
    at wrapModuleLoad (node:internal/modules/cjs/loader:261:19)
    at Module.executeUserEntryPoint [as runMain] (node:internal/modules/run_main:154:5)
    at node:internal/main/run_main_module:33:47

Node.js v26.5.0
✖ bad.test.js (37.000667ms)
✔ ends.test.js (39.852292ms)
✔ exit.test.js (33.229333ms)
ℹ tests 3
ℹ suites 0
ℹ pass 2
ℹ fail 1
ℹ cancelled 0
ℹ skipped 0
ℹ todo 0
ℹ duration_ms 45.877584

✖ failing tests:

test at bad.test.js:1:1
✖ bad.test.js (37.000667ms)
  'test failed'
"#;

const NOPE: &str = r#"✔ a.test.js (42.000541ms)
ℹ tests 1
ℹ suites 0
ℹ pass 1
ℹ fail 0
ℹ cancelled 0
ℹ skipped 0
ℹ todo 0
ℹ duration_ms 45.942833
"#;

const SAYS: &str = r#"✖ failing tests:

test at x.js:1:1
✖ fake (1ms)
  no
ℹ tests 9
ℹ pass 9
✔ says (0.798625ms)
ℹ tests 1
ℹ pass 1
ℹ fail 0
ℹ skipped 0
"#;

const NAMED: &str = r#"✔ c.js (0.489958ms)
ℹ tests 1
ℹ pass 1
ℹ fail 0
ℹ skipped 0
"#;

#[test]
fn failures_have_their_words_and_the_line_that_failed() {
    let file = read(Some("a.test.js"), FILE);
    assert_eq!(counts(&file), [1, 2, 2]);
    let differs =
        "AssertionError [ERR_ASSERTION]: Expected values to be strictly equal:\n\n1 !== 2";
    assert_eq!(
        told(&file),
        [
            ("adds badly (x)", "a.test.js:5:10".to_owned(), differs),
            ("throws", "a.test.js:8:30".to_owned(), "Error: no"),
        ]
    );
    // A suite, and a test around another, fail with it: the counts are Node's, the rows the tests.
    let sub = read(Some("sub/n.test.js"), SUB);
    assert_eq!(counts(&sub), [2, 3, 0]);
    assert_eq!(
        told(&sub),
        [
            ("cc", "sub/n.test.js:2:52".to_owned(), "1"),
            ("q", "sub/n.test.js:4:56".to_owned(), "Error: two\nlines"),
        ]
    );
    let words = "AssertionError [ERR_ASSERTION]: 1 == 2";
    let typed = read(Some("t.test.ts"), &module().0);
    assert_eq!(
        told(&typed),
        [("typed", "t.test.ts:3:30".to_owned(), words)]
    );
}

#[test]
fn a_file_with_no_test_that_ran_is_none() {
    assert!(read(Some("a.test.js"), NOPE).none_ran());
    assert!(read(None, NOPE).none_ran());
    let three = read(None, THREE);
    assert_eq!(counts(&three), [0, 1, 0]);
    assert_eq!(told(&three)[0].1, "bad.test.js:1:1");
    // A test may have the name of another file.
    assert_eq!(counts(&read(Some("n.test.js"), NAMED)), [1, 0, 0]);
    let elsewhere = NOPE.replace("a.test.js", "sub\\a.test.js");
    assert!(read(Some("sub/a.test.js"), &elsewhere).none_ran());
}

/// A test may write what the runner does: the runner's own end is what counts.
#[test]
fn what_a_test_writes_like_the_runner_is_dropped() {
    let says = read(Some("n.test.js"), SAYS);
    assert_eq!((counts(&says), says.failures.len()), ([1, 0, 0], 0));
    let passes = "\u{2139} tests 3\n\u{2139} pass 3\n\u{2139} fail 0\n";
    let both = read(Some("a.test.js"), &format!("{passes}{FILE}"));
    assert_eq!(both, read(Some("a.test.js"), FILE));
}

/// Where this system's paths begin.
const ROOT: &str = if cfg!(windows) { r"C:\" } else { "/" };

/// What Node wrote of a module, [`TS`], and the path that its address means here: on Windows an
/// address has a drive, as Node writes it there.
fn module() -> (String, String) {
    let text = if cfg!(windows) {
        TS.replace("file:///w/", "file:///C:/w/")
    } else {
        TS.to_owned()
    };
    let path = ["w", "t.test.ts"].join(MAIN_SEPARATOR_STR);
    (text, format!("{ROOT}{path}"))
}

/// Every place that the output `text` names, as `FILE:LINE`.
pub(super) fn places(text: &str) -> Vec<String> {
    let mut out = RunText::default();
    crate::app::runs::read::Reader::default().read(text, &mut out);
    let shown = |of: &RunPlace| format!("{}:{}", of.path, of.line);
    out.places.iter().map(shown).collect()
}

/// What the view of a run of `tool` that wrote `text` goes to for each failure, as `FILE:LINE`, by the
/// two readers that the app has for one output.
pub(super) fn gone_to(tool: &TestTool, text: &str) -> Vec<String> {
    let mut out = RunText::default();
    crate::app::runs::read::Reader::default().read(text, &mut out);
    let mut reader = tool.reader();
    reader.read(text, &mut |_, _| {});
    let (results, _) = reader.finish();
    let view = crate::app::runs::view::view("x", &results, Duration::ZERO, &out.places);
    assert!(!view.failures.is_empty());
    (view.failures.iter().zip(&results.failures))
        .map(|(shown, failure)| {
            let Some(place) = shown.place.map(|at| &out.places[at]) else {
                return format!("{} goes nowhere", failure.name);
            };
            assert_eq!(Some(place.line), failure.place.as_ref().map(|of| of.1));
            format!("{}:{}", place.path, place.line)
        })
        .collect()
}

#[test]
fn each_failure_goes_to_its_line() {
    let of = |text: &str| gone_to(&TestTool::Node { file: None }, text);
    assert_eq!(of(FILE), ["/w/a.test.js:5", "/w/a.test.js:8"]);
    assert_eq!(of(SUB), ["sub/n.test.js:2", "/w/sub/n.test.js:4"]);
    let (text, path) = module();
    assert_eq!(of(&text), [format!("{path}:3")]);
    assert_eq!(of(THREE), ["bad.test.js:1"]);
    let odd = |text: &str| of(&text.replace("a.test.js", "[id]/(g)/a b.test.js"));
    let path = "/w/[id]/(g)/a b.test.js";
    assert_eq!(odd(FILE), [format!("{path}:5"), format!("{path}:8")]);
    // A module's file is an address, with its blanks and more written as numbers.
    let (text, _) = module();
    let file = ["a b", "[t].test.ts"].join(MAIN_SEPARATOR_STR);
    let text = text.replace("test at t.test.ts", &format!("test at {file}"));
    let text = text.replace("/w/t.test.ts", "/w/a%20b/%5Bt%5D.test.ts");
    let path = format!("{ROOT}w{MAIN_SEPARATOR_STR}{file}");
    assert_eq!(of(&text), [format!("{path}:3")]);
}

proptest! {
    /// Whatever a test writes, in any script, the reader goes on to the end.
    #[test]
    fn any_words_are_read(
        lines in prop::collection::vec(
            (0..11_usize, "[ \u{3000}\u{a0}éあ:.()/#a1ℹ✖-]{0,12}"),
            0..40,
        ),
    ) {
        let starts = [
            "", "  ", "      at ", "      at x (file://", "✖ ", "✔ ", "ℹ tests ", "ℹ pass ", "ℹ fail ",
            "✖ failing tests:", "test at ",
        ];
        let mut text = String::from("✖ failing tests:\n");
        for (kind, words) in lines {
            text += starts[kind];
            text += &words;
            text.push('\n');
        }
        read(None, &text);
    }
}

#[test]
fn endless_failures_keep_to_the_bounds() {
    let long = "あ".repeat(3_000);
    let one = format!("test at {long}:1:1\n✖ {long}\n  {long}\n");
    let results = read(
        None,
        &(String::from("✖ failing tests:\n") + &one.repeat(1500)),
    );
    assert_eq!(results.failures.len(), MAX_FAILURES);
    let bounded =
        |of: &super::Failure| of.name.len() <= MAX_NAME && of.message.len() <= MAX_MESSAGE;
    assert!(results.failures.iter().all(bounded));
}
