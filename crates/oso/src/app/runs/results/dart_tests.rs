//! Tests of how a run of Dart's tests is read (ADR 0361, step 6). `dart.jsonl` and
//! `dart-blank.jsonl` are what `dart test` of Dart 3.13.2 wrote, and the files `flutter*.jsonl` what
//! `flutter test` of Flutter 3.47.2 did, with the paths made plain. The other events are made here, after
//! the protocol's description and Flutter's source.
//!
//! Must not depend on: the file system, threads or processes.

use std::fmt::Write as _;
use std::path::Path;
use std::time::Duration;

use oso_core::editor::RunText;
use proptest::prelude::*;
use serde_json::{Value, json};

use super::dart::{below, slashes};
use super::{MAX_MESSAGE, Results, TestTool};
use crate::app::runs::ended::{failures, tested};
use crate::app::runs::view::view;
use crate::app::shell_command::text::End;

/// The package's directory, as the system gives a path that was looked up.
const AT: &str = if cfg!(windows) { r"\\?\C:\w" } else { "/w" };

/// The address of the file at `path` from the disk's root: on Windows it has a drive.
fn address(path: &str) -> String {
    let drive = if cfg!(windows) { "/C:" } else { "" };
    format!("file://{drive}/{path}")
}

/// The events of a run of `test/a_test.dart`, after its beginning, with `end` as the last if it is one.
fn run(events: &[Value], end: Option<Value>) -> String {
    let mut text = String::new();
    let suite = json!({"id": 0, "platform": "vm", "path": "test/a_test.dart"});
    let loading = json!({"id": 1, "name": "loading test/a_test.dart", "suiteID": 0, "line": null, "url": null});
    let first = [
        json!({"protocolVersion": "0.1.1", "type": "start", "time": 0}),
        json!({"suite": suite, "type": "suite", "time": 0}),
        json!({"test": loading, "type": "testStart", "time": 0}),
        json!({"count": 1, "time": 1, "type": "allSuites"}),
    ];
    let last = end.map(|success| json!({"success": success, "type": "done", "time": 9}));
    for event in first.iter().chain(events).chain(&last) {
        writeln!(text, "{event}").unwrap();
    }
    text
}

fn loaded() -> Value {
    done(1, "success", true)
}

fn start(id: u64, name: &str, line: u64) -> Value {
    let test = json!({"id": id, "name": name, "suiteID": 0, "line": line, "column": 3, "url": address("w/test/a_test.dart")});
    json!({"test": test, "type": "testStart", "time": 2})
}

fn done(id: u64, result: &str, hidden: bool) -> Value {
    json!({"testID": id, "result": result, "skipped": false, "hidden": hidden, "type": "testDone", "time": 3})
}

fn error(id: u64, words: &str, trace: &str) -> Value {
    json!({"testID": id, "error": words, "stackTrace": trace, "isFailure": true, "type": "error", "time": 3})
}

fn read(text: &str) -> (Results, String) {
    read_at(text, "")
}

/// Reads `text` as of the package in `below` of [`AT`].
fn read_at(text: &str, below: &str) -> (Results, String) {
    let at = Path::new(AT).join(below).display().to_string();
    let mut reader = TestTool::Dart { at }.reader();
    let mut shown = String::new();
    reader.read(text, &mut |piece, _| shown.push_str(piece));
    let (results, rest) = reader.finish();
    (results, shown + &rest)
}

fn counts(results: &Results) -> [usize; 4] {
    [
        results.passed,
        results.failed,
        results.ignored,
        results.early,
    ]
}

/// Where the view goes to for each failure, and `next-error` for each error, as `FILE:LINE`.
fn gone_to(text: &str) -> [Vec<String>; 2] {
    gone_to_at(text, "")
}

fn gone_to_at(text: &str, below: &str) -> [Vec<String>; 2] {
    let (results, shown) = read_at(text, below);
    let mut out = RunText::default();
    crate::app::runs::read::Reader::default().read(&shown, &mut out);
    let at = |place: usize| format!("{}:{}", out.places[place].path, out.places[place].line);
    let shown = view("x", &results, Duration::ZERO, &out.places).failures;
    let shown = shown.iter().map(|of| of.place.map_or("nowhere".into(), at));
    let steps = failures(&out.places);
    [
        shown.collect(),
        steps.iter().map(|calls| at(calls[0])).collect(),
    ]
}

const TRACE: &str = "package:matcher            expect\ntest/help.dart 3:5         check\ntest/a_test.dart 5:7       main.<fn>\n";

/// `text`, what a tool wrote, with its addresses and paths as this system has them.
fn here(text: &str) -> String {
    on(text, cfg!(windows))
}

/// `text` as on Windows (`windows`), where an address and a path have a drive, or on Unix.
fn on(text: &str, windows: bool) -> String {
    let drive = if windows { "C:/w/" } else { "/w/" };
    text.replace("file:///w/", "file:///w:")
        .replace("/w/", drive)
        .replace(
            "file:///w:",
            &format!("file:///{}", drive.trim_start_matches('/')),
        )
}

/// Each system's rules, on every system: the files of the real runs are the package's own.
#[test]
fn the_files_of_the_real_runs_are_below_the_package_on_each_system() {
    for (windows, at) in [(true, r"\\?\C:\w\p"), (false, "/w/p")] {
        let at = slashes(at, windows);
        for text in [
            include_str!("dart.jsonl"),
            include_str!("dart-blank.jsonl"),
            include_str!("flutter.jsonl"),
            include_str!("flutter-broken.jsonl"),
            include_str!("flutter-stopped.jsonl"),
        ] {
            let text = on(text, windows);
            let events = text
                .lines()
                .filter_map(|line| serde_json::from_str(line).ok());
            for event in events {
                let event: Value = event;
                let path = event["suite"]["path"].as_str();
                let urls = ["url", "root_url"].map(|url| event["test"][url].as_str());
                let root = if windows { "file:///" } else { "file://" };
                let urls = urls.into_iter().flatten();
                let of_urls = urls.filter_map(|url| url.strip_prefix(root));
                for path in path.into_iter().chain(of_urls) {
                    let own = below(path, &at, windows).unwrap_or(path);
                    let known = ["test/", "odd/", "hang/"];
                    assert!(known.iter().any(|of| own.starts_with(of)), "{path}");
                }
            }
        }
    }
}

/// What a real `dart test` wrote: groups, a helper, a retry, one skipped and an error after its test's end.
#[test]
fn a_real_run_is_read() {
    let text = here(include_str!("dart.jsonl"));
    let (results, shown) = read_at(&text, "p");
    assert_eq!(counts(&results), [6, 7, 1, 0]);
    let failed: Vec<_> = (results.failures.iter())
        .map(|of| {
            let (path, line, _) = of.place.clone().unwrap();
            (of.name.as_str(), format!("{path}:{line}"))
        })
        .collect();
    let at = |line: usize| format!("test/a_test.dart:{line}");
    let outer = "outer in (1) [x] a.b* is $5 & #1 -x ~";
    assert_eq!(
        failed,
        [
            ("adds badly", at(11)),
            (outer, at(17)),
            ("outer deep", at(20)),
            ("after its end", at(29)),
            ("async", at(34)),
            ("made elsewhere", at(36)),
            ("twice", at(38)),
        ]
    );
    let places: Vec<_> = failed.iter().map(|(_, at)| at.clone()).collect();
    assert_eq!(gone_to_at(&text, "p")[0], places);
    assert!(
        shown.contains("\ntwo red\n{\"type\":\"done\",\"success\":true}\n"),
        "{shown}"
    );
    let said = tested(&results, &End::Code(1));
    assert_eq!(said.as_deref(), Some("7 failed, 6 passed, 1 ignored"));
}

/// Dart widens the first blank in a trace's line, though it is in the file's name, and tells no line for a
/// test of such a file.
#[test]
fn a_real_failure_in_a_file_with_a_blank_in_its_name_is_gone_to() {
    let text = include_str!("dart-blank.jsonl");
    assert!(text.contains("odd/a            b_test.dart 1:68"));
    let own = "odd/a b_test.dart:1";
    assert_eq!(gone_to_at(text, "p"), [[own], [own]]);
    let shown = read_at(text, "p").1;
    assert!(
        shown.contains("  odd/a b_test.dart 1:68  main.<fn>\n"),
        "{shown}"
    );
    // Another file's name is left as it came.
    let other = text.replace("b_test.dart 1:68", "c_test.dart 1:68");
    assert!(
        read_at(&other, "p")
            .1
            .contains("odd/a            c_test.dart 1:68")
    );
}

/// The error of a failed widget test says only that its words are above: they were printed, with the place.
#[test]
fn a_failed_widget_test_goes_to_the_place_that_was_printed_before_its_error() {
    let own = address("w/test/a_test.dart");
    let dump = format!(
        "\u{2550}\u{2550}\u{2561} EXCEPTION CAUGHT BY FLUTTER TEST FRAMEWORK \u{255e}\u{2550}\u{2550}\n\
         The following TestFailure was thrown running a test:\nExpected: exactly one matching candidate\n\n\
         When the exception was thrown, this was the stack:\n\
         #0      fail (package:matcher/src/expect/expect.dart:149:31)\n\
         #4      main.<anonymous closure> ({own}:19:5)\n<asynchronous suspension>\n\
         #5      main.<anonymous closure> ({own}:29:5)"
    );
    let above = "Test failed. See exception logs above.\nThe test description was: a";
    let print =
        |text: &str| json!({"testID": 2, "messageType": "print", "message": text, "type": "print"});
    let of = |prints: Vec<Value>, words: &str| {
        let mut events = vec![loaded(), start(2, "a", 4)];
        events.extend(prints);
        events.extend([error(2, words, ""), done(2, "error", false)]);
        run(&events, Some(json!(false)))
    };
    let whole = if cfg!(windows) {
        r"C:\w\test\a_test.dart"
    } else {
        "/w/test/a_test.dart"
    };
    let place = format!("{whole}:19");
    // As one event, or a line in each.
    let lines = dump.lines().map(print).collect();
    for prints in [vec![print("before"), print(&dump)], lines] {
        let text = of(prints, above);
        assert_eq!(gone_to(&text), [[place.as_str()], [place.as_str()]]);
        let (results, _) = read(&text);
        let message = &results.failures[0].message;
        assert!(message.contains("exactly one matching") && !message.contains("logs above"));
    }
    // What a test prints itself is no place of its failure.
    let begins = "test/a_test.dart:4";
    assert_eq!(
        gone_to(&of(vec![print(&format!("#1  f ({own}:9:1)"))], above))[0],
        [begins]
    );
    assert_eq!(gone_to(&of(vec![print(&dump)], "another"))[0], [begins]);
}

/// `flutter.jsonl` is what `flutter test --machine` of 3.47.2 wrote, with the paths put in place.
#[test]
fn a_real_run_of_flutter_is_read() {
    let text = here(include_str!("flutter.jsonl"));
    let (results, shown) = read_at(&text, "p");
    assert_eq!(counts(&results), [3, 7, 1, 0]);
    let failed: Vec<_> = (results.failures.iter())
        .map(|of| {
            let (path, line, _) = of.place.clone().unwrap();
            assert!(!of.message.is_empty(), "{}", of.name);
            (of.name.as_str(), format!("{path}:{line}"))
        })
        .collect();
    let at = |line: usize| format!("test/a_test.dart:{line}");
    assert_eq!(
        failed,
        [
            ("shows badly", at(13)),
            ("outer by a helper (1)", at(18)),
            ("outer plain", at(21)),
            ("throws in build", at(25)),
            ("throws twice", at(28)),
            ("in variants (variant: TargetPlatform.android)", at(33)),
            ("made elsewhere", at(40)),
        ]
    );
    assert!(!shown.contains("startedProcess"), "{shown}");
    let said = tested(&results, &End::Code(1));
    assert_eq!(said.as_deref(), Some("7 failed, 3 passed, 1 ignored"));
}

/// Flutter writes the first error's place after words of its own.
#[test]
fn a_real_file_of_flutter_that_does_not_compile_failed_where_its_first_error_is() {
    let text = here(include_str!("flutter-broken.jsonl"));
    let (results, shown) = read_at(&text, "p");
    assert_eq!(counts(&results), [0, 1, 0, 0]);
    let place = results.failures[0].place.clone();
    assert_eq!(place, Some(("test/broken_test.dart".into(), 1, Some(86))));
    assert!(
        shown.contains("\n  test/broken_test.dart:1:86: Error: Can't find"),
        "{shown}"
    );
}

/// Asked to end, Flutter says that the run did not go well, and ends with 0 all the same.
#[test]
fn a_real_run_of_flutter_that_was_stopped_is_no_good_one_whatever_its_code() {
    let text = here(include_str!("flutter-stopped.jsonl"));
    let (results, _) = read_at(&text, "p");
    assert_eq!(counts(&results), [0, 1, 0, 0]);
    assert_eq!(
        tested(&results, &End::Code(0)).as_deref(),
        Some("hangs failed")
    );
}

#[test]
fn flutter_s_own_line_is_not_shown_and_another_is() {
    let own = r#"[{"event":"test.startedProcess","params":{"vmServiceUri":null}}]"#;
    let text = format!("[1, 2]\n{own}\n{}", run(&[loaded()], Some(json!(true))));
    assert_eq!(read(&text).1, "[1, 2]\n");
}

#[test]
fn each_test_counts_by_how_it_ended() {
    let skipped = json!({"testID": 4, "result": "success", "skipped": true, "hidden": false, "type": "testDone"});
    let text = run(
        &[
            loaded(),
            start(2, "adds", 3),
            json!({"testID": 2, "messageType": "print", "message": "\u{1b}[31mhi\u{1b}[0m", "type": "print"}),
            done(2, "success", false),
            start(3, "outer adds", 4),
            error(3, "Expected: <2>\n  Actual: <1>\n", TRACE),
            done(3, "failure", false),
            start(4, "later", 8),
            skipped,
            json!({"type": "a new one", "testID": 3}),
        ],
        Some(json!(false)),
    );
    let (results, shown) = read(&format!("Resolving dependencies...\n{text}"));
    assert_eq!(counts(&results), [1, 1, 1, 0]);
    assert_eq!(
        shown,
        format!(
            "Resolving dependencies...\nhi\nerror in outer adds\n  Expected: <2>\n    Actual: <1>\n  {}\n",
            TRACE.trim_end().replace('\n', "\n  ")
        )
    );
    let failure = &results.failures[0];
    assert_eq!(failure.name, "outer adds");
    assert_eq!(failure.message, "Expected: <2>\n  Actual: <1>");
    assert_eq!(failure.place, Some(("test/a_test.dart".into(), 5, Some(7))));
    let said = tested(&results, &End::Code(1));
    assert_eq!(said.as_deref(), Some("1 failed, 1 passed, 1 ignored"));
}

/// The helper's call is not where a person looks first, and all the calls are one error.
#[test]
fn a_failure_goes_to_its_own_file_else_to_where_the_test_begins() {
    let of = |trace: &str| {
        let failed = [
            loaded(),
            start(2, "a", 4),
            error(2, "no", trace),
            done(2, "error", false),
        ];
        gone_to(&run(&failed, Some(json!(false))))
    };
    let own = "test/a_test.dart:5";
    let [shown, _] = of(TRACE);
    assert_eq!(shown, [own]);
    let whole = format!(
        "#0      fail (package:matcher/src/x.dart:149:31)\n#1      main.<anonymous closure> ({}:5:7)\n<asynchronous suspension>\n",
        address("w/test/a_test.dart")
    );
    let path = if cfg!(windows) {
        r"C:\w\test\a_test.dart"
    } else {
        "/w/test/a_test.dart"
    };
    assert_eq!(of(&whole)[0], [format!("{path}:5")]);
    let begins = "test/a_test.dart:4";
    for trace in ["", "test/help.dart 3:5  check\n", "dart:async  f\n"] {
        assert_eq!(of(trace), [[begins], [begins]], "{trace}");
    }
}

#[test]
fn a_file_that_does_not_compile_failed_where_its_error_is() {
    let words = "Failed to load \"test/a_test.dart\":\ntest/a_test.dart:7:3: Error: Expected ';' after this.\n  a\n  ^\n";
    let text = run(
        &[error(1, words, ""), done(1, "error", false)],
        Some(json!(false)),
    );
    let (results, _) = read(&text);
    assert_eq!(counts(&results), [0, 1, 0, 0]);
    assert_eq!(gone_to(&text)[0], ["test/a_test.dart:7"]);
    assert_eq!(
        tested(&results, &End::Code(1)).as_deref(),
        Some("loading test/a_test.dart failed")
    );
}

/// `test()` in a helper has its own place there, and the file's as the root's.
#[test]
fn a_test_that_a_helper_makes_begins_in_its_file() {
    let mut started = start(2, "a", 9);
    for (key, value) in [
        ("url", json!("package:help/help.dart")),
        ("root_url", json!(address("w/test/a_test.dart"))),
        ("root_line", json!(6)),
        ("root_column", json!(1)),
    ] {
        started["test"][key] = value;
    }
    let text = run(
        &[loaded(), started, done(2, "failure", false)],
        Some(json!(false)),
    );
    assert_eq!(gone_to(&text)[0], ["test/a_test.dart:6"]);
}

#[test]
fn a_test_that_begins_outside_the_package_is_gone_to_by_its_whole_path() {
    let mut started = start(2, "a", 9);
    started["test"]["url"] = json!(address("else/b_test.dart"));
    let text = run(
        &[loaded(), started, done(2, "failure", false)],
        Some(json!(false)),
    );
    let drive = if cfg!(windows) { "C:" } else { "" };
    assert_eq!(gone_to(&text)[0], [format!("{drive}/else/b_test.dart:9")]);
}

/// Tried again, a test may pass after an error; and one may fail after it had passed.
#[test]
fn an_error_alone_is_no_failure_unless_the_test_had_ended() {
    let before = [
        loaded(),
        start(2, "a", 4),
        error(2, "no", TRACE),
        done(2, "success", false),
    ];
    assert_eq!(
        counts(&read(&run(&before, Some(json!(true)))).0),
        [1, 0, 0, 0]
    );
    let after = [
        loaded(),
        start(2, "a", 4),
        done(2, "success", false),
        error(2, "late", TRACE),
    ];
    let (results, _) = read(&run(&after, Some(json!(false))));
    assert_eq!(counts(&results), [0, 1, 0, 0]);
    assert_eq!(results.failures[0].message, "late");
}

/// Whatever the program ended with, a run is no good one unless it said so itself.
#[test]
fn a_run_that_does_not_say_that_it_did_well_did_not() {
    let went = [
        loaded(),
        start(2, "a", 4),
        done(2, "success", false),
        start(3, "b", 6),
    ];
    let said = |text: &str, code| tested(&read(text).0, &End::Code(code));
    for end in [None, Some(Value::Null)] {
        let text = run(&went, end);
        assert_eq!(counts(&read(&text).0), [1, 0, 0, 1]);
        assert_eq!(gone_to(&text)[0], ["test/a_test.dart:6"]);
        let words = Some("1 program ended early, 1 passed".to_owned());
        assert_eq!([said(&text, 0), said(&text, 1)], [words.clone(), words]);
    }
    let ended = &went[..3];
    assert_eq!(
        said(&run(ended, Some(json!(true))), 0).as_deref(),
        Some("a passed")
    );
    assert_eq!(said(&run(ended, Some(json!(true))), 1), None);
    let not_well = said(&run(ended, Some(json!(false))), 0).unwrap();
    assert!(not_well.contains("ended early"), "{not_well}");
    // A result that is missing or not known is no pass.
    let mut odd = went[2].clone();
    odd["result"] = json!("fine");
    let text = run(&[loaded(), start(2, "a", 4), odd], Some(json!(true)));
    assert_eq!(counts(&read(&text).0), [0, 1, 0, 0]);
    // What fails before any event, as where a package is missing, is said by its exit code.
    assert_eq!(said("Could not find package `test`.\n", 65), None);
}

#[test]
fn a_run_of_no_test_says_so() {
    let (results, _) = read(&run(&[loaded()], Some(json!(false))));
    assert_eq!(
        tested(&results, &End::Code(79)).as_deref(),
        Some("No test ran")
    );
    assert_eq!(tested(&results, &End::Code(1)), None);
}

#[test]
fn what_is_kept_of_a_test_has_a_bound() {
    let print = json!({"testID": 2, "message": "é".repeat(MAX_MESSAGE), "type": "print"});
    let mut events = vec![loaded(), start(2, &"n".repeat(9000), 4)];
    events.extend(std::iter::repeat_n(print, 5));
    events.push(done(2, "failure", false));
    let (results, _) = read(&run(&events, Some(json!(false))));
    let failure = &results.failures[0];
    assert!(failure.message.len() <= MAX_MESSAGE && failure.name.len() <= super::MAX_NAME);
}

proptest! {
    /// Events in any order, twice or missing, never make the reader stop or a run a good one that said it
    /// was none.
    #[test]
    fn events_in_any_order_are_read_to_the_end(picked in proptest::collection::vec(0usize..11, 0..24)) {
        let all = [
            start(2, "a", 4),
            start(3, "b", 6),
            done(2, "success", false),
            done(2, "failure", false),
            done(3, "success", true),
            error(2, "no", TRACE),
            error(3, "", ""),
            error(99, "no", TRACE),
            done(99, "error", false),
            json!({"type": "error"}),
            json!({"testID": 2, "message": "x\ry\n", "type": "print"}),
        ];
        let events: Vec<Value> = picked.iter().map(|at| all[*at].clone()).collect();
        for end in [None, Some(json!(false))] {
            let (results, _) = read(&run(&events, end));
            let said = tested(&results, &End::Code(0)).unwrap_or_default();
            prop_assert!(!said.contains("passed") || results.failed + results.early > 0, "{}", said);
        }
    }
}
