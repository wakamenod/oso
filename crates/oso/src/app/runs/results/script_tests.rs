//! Tests of what vitest 5.1.2 and jest 30.5.2 wrote (ADR 0361, step 5), as they wrote it, with the project
//! moved to `/w`.
//!
//! Must not depend on: the file system, threads or processes.

use super::node_tests::{gone_to, places};
use super::{Results, TestTool};

/// `vitest run a.test.js`.
const VITEST: &str = r#" RUN  v5.1.2 /w

 ❯ a.test.js (6 tests | 3 failed | 1 skipped) 5ms
   ✓ adds 1ms
   × adds badly (x) 3ms
   ❯ outer (4)
     ❯ in (1)
       × throws 0ms
     ↓ later
     ✓ is 1 0ms
     × is 2 0ms

⎯⎯⎯⎯⎯⎯⎯ Failed Tests 3 ⎯⎯⎯⎯⎯⎯⎯

 FAIL  a.test.js > adds badly (x)
AssertionError: expected 1 to be 2 // Object.is equality

- Expected
+ Received

- 2
+ 1

 ❯ a.test.js:5:13
      3| test('adds', () => { expect(1).toBe(1); });
      4| test('adds badly (x)', () => {
      5|   expect(1).toBe(2);
       |             ^
      6| });
      7| describe('outer', () => {

⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯[1/3]⎯

 FAIL  a.test.js > outer > in > throws
Error: no
 ❯ fails a.test.js:2:29
      1| import { test, it, describe, expect } from 'vitest';
      2| const fails = () => { throw new Error('no'); };
       |                             ^
      3| test('adds', () => { expect(1).toBe(1); });
      4| test('adds badly (x)', () => {
 ❯ a.test.js:8:47

⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯[2/3]⎯

 FAIL  a.test.js > outer > is 2
AssertionError: expected 2 to be 1 // Object.is equality

- Expected
+ Received

- 1
+ 2

 ❯ a.test.js:10:47
      8|   describe('in', () => { it('throws', () => { fails(); }); });
      9|   it.skip('later', () => {});
     10|   it.each([1, 2])('is %i', (n) => { expect(n).toBe(1); });
       |                                               ^
     11| });
     12|

⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯[3/3]⎯


 Test Files  1 failed (1)
      Tests  3 failed | 2 passed | 1 skipped (6)
   Start at  14:26:43
   Duration  113ms (transform 54%, import 22%, tests 15%, worker 8%)
"#;
/// `-t` with a name that no test has.
const VITEST_NONE: &str = r#" RUN  v5.1.2 /w

 ↓ a.test.js (6 tests | 6 skipped)

 Test Files  1 skipped (1)
      Tests  6 skipped (6)
   Start at  14:26:43
   Duration  90ms (import 54%, transform 25%, worker 21%, environment 1%)
"#;
/// A file that does not parse.
const VITEST_BAD: &str = r#" RUN  v5.1.2 /w

 ❯ bad.test.js (0 test)

⎯⎯⎯⎯⎯⎯ Failed Suites 1 ⎯⎯⎯⎯⎯⎯⎯

 FAIL  bad.test.js [ bad.test.js ]
RolldownError: Parse failure: Parse failed with 1 error:
Expected a semicolon or an implicit semicolon after a statement, but found none
1: import { test } from "/@fs/w/../node_modules/vitest/dist/index.js"; syntax error here
                                                                                                                                ^
At file: /bad.test.js:1:125
  File: /bad.test.js:1:125
  1  |  ...scratchpad/s5/npm/node_modules/vitest/dist/index.js"; syntax error here
     |                                                                 ^
  2  |  
 ❯ error ../node_modules/rolldown/dist/shared/logs-DLa4CA2_.mjs:195:24
 ❯ normalizeParseError ../node_modules/rolldown/dist/parse-ast-index.mjs:25:9
 ❯ wrap ../node_modules/rolldown/dist/parse-ast-index.mjs:5:39
 ❯ parseAstAsync ../node_modules/rolldown/dist/parse-ast-index.mjs:54:9
 ❯ ssrTransformScript ../node_modules/vite/dist/node/chunks/node.js:22363:9
 ❯ loadAndTransform ../node_modules/vite/dist/node/chunks/node.js:25067:64

⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯[1/1]⎯


 Test Files  1 failed (1)
      Tests  no tests
   Start at  14:26:44
   Duration  90ms (worker 97%, environment 3%)
"#;
/// A file whose path has blanks and brackets, and a helper beside it.
const VITEST_ODD: &str = r#" RUN  v5.1.2 /w

 ❯ a b/[i]/(g)/f.test.js (3 tests | 3 failed) 4ms
   ❯ o (3)
     × x 3ms
     × y 0ms
     × z 0ms

⎯⎯⎯⎯⎯⎯⎯ Failed Tests 3 ⎯⎯⎯⎯⎯⎯⎯

 FAIL  a b/[i]/(g)/f.test.js > o > x
AssertionError: expected 1 to be 2 // Object.is equality

- Expected
+ Received

- 2
+ 1

 ❯ a b/[i]/(g)/f.test.js:5:15
      3| describe('o',()=>{
      4|   test('x',()=>{
      5|     expect(1).toBe(2);
       |               ^
      6|   });
      7|   test('y',()=>{

⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯[1/3]⎯

 FAIL  a b/[i]/(g)/f.test.js > o > y
Error: in help
 ❯ help a b/[i]/(g)/h.js:2:9
      1| export const help = () => {
      2|   throw new Error('in help');
       |         ^
      3| };
      4|
 ❯ a b/[i]/(g)/f.test.js:8:5

⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯[2/3]⎯

 FAIL  a b/[i]/(g)/f.test.js > o > z
Error: late
 ❯ a b/[i]/(g)/f.test.js:11:26
      9|   });
     10|   test('z',async()=>{
     11|     await Promise.reject(new Error('late'));
       |                          ^
     12|   });
     13| });

⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯[3/3]⎯


 Test Files  1 failed (1)
      Tests  3 failed (3)
   Start at  00:54:11
   Duration  81ms (transform 53%, import 23%, tests 17%, worker 7%)
"#;
/// `jest a.test.js`.
const JEST: &str = r#"FAIL ./a.test.js
  ✓ adds (1 ms)
  ✕ adds badly (x) (1 ms)
  outer
    ✓ is 1
    ✕ is 2
    ○ skipped later
    in
      ✕ throws

  ● adds badly (x)

    expect(received).toBe(expected) // Object.is equality

    Expected: 2
    Received: 1

      3 | test('adds', () => { expect(1).toBe(1); });
      4 | test('adds badly (x)', () => {
    > 5 |   expect(1).toBe(2);
        |             ^
      6 | });
      7 | describe('outer', () => {
      8 |   describe('in', () => { it('throws', () => { fails(); }); });

      at Object.toBe (a.test.js:5:13)

  ● outer › in › throws

    no

      1 |
    > 2 | const fails = () => { throw new Error('no'); };
        |                             ^
      3 | test('adds', () => { expect(1).toBe(1); });
      4 | test('adds badly (x)', () => {
      5 |   expect(1).toBe(2);

      at fails (a.test.js:2:29)
      at Object.fails (a.test.js:8:47)

  ● outer › is 2

    expect(received).toBe(expected) // Object.is equality

    Expected: 1
    Received: 2

       8 |   describe('in', () => { it('throws', () => { fails(); }); });
       9 |   it.skip('later', () => {});
    > 10 |   it.each([1, 2])('is %i', (n) => { expect(n).toBe(1); });
         |                                               ^
      11 | });
      12 |

      at toBe (a.test.js:10:47)

Test Suites: 1 failed, 1 total
Tests:       3 failed, 1 skipped, 2 passed, 6 total
Snapshots:   0 total
Time:        0.258 s
Ran all test suites matching a.test.js.
"#;
/// `-t` with a name that no test has.
const JEST_NONE: &str = r#"Test Suites: 1 skipped, 0 of 1 total
Tests:       6 skipped, 6 total
Snapshots:   0 total
Time:        0.097 s, estimated 1 s
Ran all test suites matching a.test.js with tests matching "nope".
"#;
/// A test that calls `process.exit(0)`.
const JEST_EXIT: &str = r#"  ●  process.exit called with "0"

    > 1 |  test('ends', () => { process.exit(0); }); test('after', () => {});
        |                               ^
      2 |

      at Object.exit (exit.test.js:1:31)
"#;
/// A file that does not parse.
const JEST_BAD: &str = r#"FAIL ./bad.test.js
  ● Test suite failed to run

    Jest encountered an unexpected token

    Jest failed to parse a file. This happens e.g. when your code or its dependencies use non-standard JavaScript syntax, or when Jest is not configured to support such syntax.

    Out of the box Jest supports Babel, which will be used to transform your files into valid JS based on your Babel configuration.

    By default "node_modules" folder is ignored by transformers.

    Here's what you can do:
     • If you are trying to use TypeScript, see https://jestjs.io/docs/getting-started#using-typescript
     • To have some of your "node_modules" files transformed, you can specify a custom "transformIgnorePatterns" in your config.
     • If you need a custom transformation, specify a "transform" option in your config.
     • If you simply want to mock your non-JS modules (e.g. binary assets) you can stub them out with the "moduleNameMapper" config option.

    You'll find more details and examples of these config options in the docs:
    https://jestjs.io/docs/configuration
    For information about custom transformations, see:
    https://jestjs.io/docs/code-transformation

    Details:

    SyntaxError: /w/bad.test.js: Missing semicolon. (1:7)

    > 1 |  syntax error here
        |        ^
      2 |

      at constructor (../node_modules/@babel/parser/src/parse-error.ts:96:45)
      at Parser.toParseError [as raise] (../node_modules/@babel/parser/src/tokenizer/index.ts:1564:19)
      at Parser.raise [as semicolon] (../node_modules/@babel/parser/src/parser/util.ts:160:10)
      at Parser.semicolon [as parseExpressionStatement] (../node_modules/@babel/parser/src/parser/statement.ts:1426:10)
      at Parser.parseExpressionStatement [as parseStatementContent] (../node_modules/@babel/parser/src/parser/statement.ts:751:19)
      at Parser.parseStatementContent [as parseStatementLike] (../node_modules/@babel/parser/src/parser/statement.ts:522:17)
      at Parser.parseStatementLike [as parseModuleItem] (../node_modules/@babel/parser/src/parser/statement.ts:459:17)
      at Parser.parseModuleItem [as parseBlockOrModuleBlockBody] (../node_modules/@babel/parser/src/parser/statement.ts:1506:16)
      at Parser.parseBlockOrModuleBlockBody [as parseBlockBody] (../node_modules/@babel/parser/src/parser/statement.ts:1480:10)
      at Parser.parseBlockBody [as parseProgram] (../node_modules/@babel/parser/src/parser/statement.ts:241:10)
      at Parser.parseProgram [as parseTopLevel] (../node_modules/@babel/parser/src/parser/statement.ts:215:25)
      at Parser.parseTopLevel [as parse] (../node_modules/@babel/parser/src/parser/index.ts:83:25)
      at parse (../node_modules/@babel/parser/src/index.ts:86:38)
      at parser (../node_modules/@babel/core/src/parser/index.ts:29:19)
          at parser.next (<anonymous>)
      at normalizeFile (../node_modules/@babel/core/src/transformation/normalize-file.ts:49:24)
          at normalizeFile.next (<anonymous>)
      at run (../node_modules/@babel/core/src/transformation/index.ts:41:36)
          at run.next (<anonymous>)
      at transform (../node_modules/@babel/core/src/transform.ts:29:20)
          at transform.next (<anonymous>)
      at evaluateSync (../node_modules/gensync/index.js:251:28)
      at sync (../node_modules/gensync/index.js:89:14)
      at fn (../node_modules/@babel/core/src/errors/rewrite-stack-trace.ts:99:14)
      at transformSync (../node_modules/@babel/core/src/transform.ts:66:52)

Test Suites: 1 failed, 1 total
Tests:       0 total
Snapshots:   0 total
Time:        0.132 s
Ran all test suites matching bad.test.js.
"#;
/// As [`VITEST_ODD`]. jest changes the path after a `)`.
const JEST_ODD: &str = r#"FAIL a b/[i]/(g)/f.test.js
  o
    ✕ x (1 ms)
    ✕ y
    ✕ z (1 ms)

  ● o › x

    expect(received).toBe(expected) // Object.is equality

    Expected: 2
    Received: 1

      3 | describe('o',()=>{
      4 |   test('x',()=>{
    > 5 |     expect(1).toBe(2);
        |               ^
      6 |   });
      7 |   test('y',()=>{
      8 |     help();

      at Object.toBe (/w/a b/[i]/(g)../../../../../../../../../f.test.js:5:15)

  ● o › y

    in help

      1 | module.exports.help = () => {
    > 2 |   throw new Error('in help');
        |         ^
      3 | };
      4 |

      at module.exports.help (/w/a b/[i]/(g)../../../../../../../../../h.js:2:9)
      at Object.help (/w/a b/[i]/(g)../../../../../../../../../f.test.js:8:5)

  ● o › z

    late

       9 |   });
      10 |   test('z',async()=>{
    > 11 |     await Promise.reject(new Error('late'));
         |                          ^
      12 |   });
      13 | });
      14 |

      at Object.<anonymous> (/w/a b/[i]/(g)../../../../../../../../../f.test.js:11:26)

Test Suites: 1 failed, 1 total
Tests:       3 failed, 3 total
Snapshots:   0 total
Time:        0.123 s
Ran all test suites within paths "a b/[i]/(g)/f.test.js".
"#;

const V: TestTool = TestTool::Vitest { one: true };
const J: TestTool = TestTool::Jest;

fn read(tool: &TestTool, text: &str) -> Results {
    let mut reader = tool.reader();
    reader.read(text, &mut |_, _| {});
    reader.finish().0
}

fn counts(tool: &TestTool, text: &str) -> [usize; 4] {
    let read = read(tool, text);
    [read.passed, read.failed, read.ignored, read.early]
}

/// Each failure's name, its place, and the first line of why.
fn told(tool: &TestTool, text: &str) -> Vec<[String; 3]> {
    let read = read(tool, text);
    (read.failures.iter())
        .map(|of| {
            let place = of.place.as_ref();
            let place = place.map_or_else(String::new, |(path, line, _)| format!("{path}:{line}"));
            let why = of.message.lines().next().unwrap_or_default();
            [of.name.clone(), place, why.to_owned()]
        })
        .collect()
}

#[test]
fn the_counts_are_those_that_the_tool_tells() {
    assert_eq!(counts(&V, VITEST), [2, 3, 1, 0]);
    assert_eq!(counts(&J, JEST), [2, 3, 1, 0]);
    for (tool, text) in [(&V, VITEST_NONE), (&J, JEST_NONE)] {
        assert_eq!(counts(tool, text), [0, 0, 6, 0]);
        assert!(read(tool, text).none_ran());
    }
    // A file that was not loaded, of which no test is counted.
    assert_eq!(counts(&V, VITEST_BAD), [0, 1, 0, 0]);
    assert_eq!(counts(&J, JEST_BAD), [0, 1, 0, 0]);
    assert_eq!(counts(&V, VITEST_ODD), [0, 3, 0, 0]);
    assert_eq!(counts(&J, JEST_ODD), [0, 3, 0, 0]);
}

#[test]
fn failures_have_their_names_their_words_and_the_line_that_failed() {
    let equal = "AssertionError: expected 1 to be 2 // Object.is equality";
    assert_eq!(
        told(&V, VITEST),
        [
            ["adds badly (x)", "a.test.js:5", equal],
            ["outer > in > throws", "a.test.js:2", "Error: no"],
            [
                "outer > is 2",
                "a.test.js:10",
                "AssertionError: expected 2 to be 1 // Object.is equality"
            ],
        ]
    );
    let equal = "expect(received).toBe(expected) // Object.is equality";
    assert_eq!(
        told(&J, JEST),
        [
            ["adds badly (x)", "a.test.js:5", equal],
            ["outer › in › throws", "a.test.js:2", "no"],
            ["outer › is 2", "a.test.js:10", equal],
        ]
    );
    // The test's own line, not that of the helper that it called.
    let odd = |tool, text| told(tool, text).into_iter().map(|[_, place, _]| place);
    let lines = [5, 8, 11].map(|line| format!("a b/[i]/(g)/f.test.js:{line}"));
    assert!(odd(&V, VITEST_ODD).eq(lines.clone()));
    assert!(odd(&J, JEST_ODD).eq(lines));
    // None in a package that the project uses.
    for (tool, text) in [(&V, VITEST_BAD), (&J, JEST_BAD)] {
        let [[name, place, _]] = &told(tool, text)[..] else {
            panic!("one failure");
        };
        assert_eq!((name.as_str(), place.as_str()), ("bad.test.js", ""));
    }
}

/// The two readers of one output agree on each failure's place.
#[test]
fn each_failure_goes_to_its_line() {
    let lines = ["a.test.js:5", "a.test.js:2", "a.test.js:10"];
    assert_eq!(gone_to(&V, VITEST), lines);
    assert_eq!(gone_to(&J, JEST), lines);
    let lines = |at: &str| [5, 8, 11].map(|line| format!("{at}a b/[i]/(g)/f.test.js:{line}"));
    assert_eq!(gone_to(&V, VITEST_ODD), lines(""));
    assert_eq!(gone_to(&J, JEST_ODD), lines("/w/"));
    // A directory with a blank and brackets, which jest writes from the run's directory.
    let short = JEST.replace("a.test.js", "a b/[i].test.js");
    assert_eq!(gone_to(&J, &short)[0], "a b/[i].test.js:5");
}

#[test]
fn a_test_that_ends_jest_is_an_early_end() {
    let read = read(&J, JEST_EXIT);
    assert_eq!((read.early, read.failed, read.passed), (1, 0, 0));
    let [failure] = &read.failures[..] else {
        panic!("one failure");
    };
    assert!(failure.early);
    assert_eq!(failure.name, "the test program");
    assert!(
        failure
            .message
            .starts_with("process.exit called with \"0\"\n")
    );
}

/// Where one file was asked for, that vitest took others is told; where all were, it is not.
#[test]
fn the_files_that_ran_are_told_only_where_one_was_asked_for() {
    let three = VITEST.replace(
        "Test Files  1 failed (1)",
        "Test Files  1 failed | 2 passed (3)",
    );
    assert_ne!(three, VITEST);
    assert_eq!(read(&V, &three).files, 3);
    assert_eq!(read(&V, VITEST).files, 0);
    assert_eq!(read(&TestTool::Vitest { one: false }, &three).files, 0);
}

/// Several tests may fail for one reason, which stands below them all.
#[test]
fn a_reason_told_once_is_each_test_s() {
    let head = " FAIL  a.test.js > adds badly (x)\n";
    let two = VITEST.replace(head, &format!("{head} FAIL  a.test.js > too\n"));
    let told = told(&V, &two);
    assert_eq!(told.len(), 4);
    assert_eq!(told[0][1..], told[1][1..]);
    assert_eq!(told[1][0], "too");
}

#[test]
fn the_places_of_the_whole_output_are_these() {
    let lines = [5, 2, 8, 10].map(|line| format!("a.test.js:{line}"));
    assert_eq!(places(VITEST), lines);
    assert_eq!(places(JEST), lines);
    assert_eq!(places(JEST_EXIT), ["exit.test.js:1"]);
    assert!(places(VITEST_NONE).is_empty() && places(JEST_NONE).is_empty());
    let odd = |at: &str, helper: &str| {
        let own = |line| format!("{at}a b/[i]/(g)/f.test.js:{line}");
        [own(5), format!("{helper}[i]/(g)/h.js:2"), own(8), own(11)]
    };
    // vitest writes a helper's name and its path with a blank between, as the path itself has one.
    assert_eq!(places(VITEST_ODD), odd("", "b/"));
    assert_eq!(places(JEST_ODD), odd("/w/", "/w/a b/"));
}

proptest::proptest! {
    /// Whatever a test writes, both readers come to an end, and the failures kept have a bound.
    #[test]
    fn any_lines_are_read(picked in proptest::collection::vec(0..14_usize, 0..60)) {
        let lines = [
            "", "  ", " FAIL  ", " FAIL  a.js > b", " FAIL  a.js [ a.js ]", " ❯ ", " ❯ x a.js:1:2",
            " ❯ :1:", "⎯⎯⎯⎯", " Test Files  9 failed | x (", "      Tests  1 passed (1)",
            "  ● ", "      at x (a.js:1:2)", "Tests: 99999999999999999999999 failed, 1 passed",
        ];
        let text: String = picked.iter().map(|at| format!("{}\n", lines[*at])).collect();
        for tool in [&V, &J] {
            proptest::prop_assert!(read(tool, &text).failures.len() <= picked.len());
        }
        places(&text);
    }
}
