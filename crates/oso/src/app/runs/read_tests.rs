//! Tests of the places a run's output names (ADR 0361). The outputs are what cargo, Go, Node, make
//! and others wrote on small projects, with the paths made plain.
//!
//! Must not depend on: the file system, threads or processes.

use oso_core::editor::RunSeverity::{Error, Note, Warning};
use oso_core::editor::{RunSeverity, RunText};
use proptest::prelude::*;

use super::*;

type Named = (String, usize, Option<usize>, RunSeverity);

fn read(text: &str) -> RunText {
    let mut out = RunText::default();
    Reader::default().read(text, &mut out);
    for place in &out.places {
        let shown = &out.text[place.range.clone().unwrap()];
        let address = shown.starts_with("file:");
        assert!(address || shown.starts_with(&place.path), "{shown:?}");
    }
    out
}

fn named(text: &str) -> Vec<Named> {
    (read(text).places.into_iter())
        .map(|place| (place.path, place.line, place.column, place.severity))
        .collect()
}

fn one(path: &str, line: usize, column: Option<usize>, bad: RunSeverity) -> Vec<Named> {
    vec![(path.into(), line, column, bad)]
}

#[test]
fn each_pattern_is_one_the_crate_takes() {
    let Patterns {
        place,
        arrow,
        absolute,
        python,
        assertion,
        ocaml,
        typescript,
        call,
        made,
        jest,
        java,
        compiler: [kotlin, maven],
        dart: [dart, frame],
        head,
        after,
    } = Patterns::new();
    for pattern in [
        place, arrow, absolute, python, assertion, ocaml, typescript, call, made, jest, java,
        kotlin, maven, dart, frame, head, after,
    ] {
        assert!(pattern.is_some());
    }
}

/// Java names the file alone; the class's package tells the directory.
#[test]
fn a_call_of_java_s_is_in_the_directory_of_its_package() {
    let text = "    java.lang.IllegalStateException: at x (y)\n\
        \x20       at app//p.q.OneTest$Inner.deep(OneTest.java:20)\n\
        \x20       at java.base/java.lang.reflect.Method.invoke(Method.java:565)\n\
        \x20       at java.base/jdk.internal.Native.invoke0(Native Method)\n\
        \x20       at shop.SumsTest.adds two numbers(SumsTest.kt:7) ~[test/:na]\n\
        \x20       at Bare.<init>(Bare.java:3)\n";
    let places = read(text).places;
    let told: Vec<_> = (places.iter())
        .map(|of| (of.directory.as_deref(), of.path.as_str(), of.line))
        .collect();
    assert_eq!(
        told,
        [
            (Some("p/q"), "OneTest.java", 20),
            (Some("java/lang/reflect"), "Method.java", 565),
            (Some("shop"), "SumsTest.kt", 7),
            (None, "Bare.java", 3),
        ]
    );
    // They are the calls of one failure.
    assert!(
        places
            .iter()
            .all(|of| of.trace.is_some() && of.trace == places[0].trace)
    );
}

/// The forms of Java's tools are read in every run, and take nothing from the others'.
#[test]
fn other_tools_places_are_as_they_were() {
    let cargo = "error[E0425]: cannot find value `x` in this scope\n  --> src/main.rs:4:5\n   |\n\
        warning: unused variable: `e`\n  --> src/at.rs:9:1\n\
        thread 'at::adds' panicked at src/lib.rs:7:9:\nassertion failed\n   3: a::b\n\
        \x20            at ./src/lib.rs:7:9\n";
    let of = |path: &str, line, column, bad| (path.to_owned(), line, column, bad);
    let expected = [
        of("src/main.rs", 4, Some(5), Error),
        of("src/at.rs", 9, Some(1), Warning),
        of("src/lib.rs", 7, Some(9), Error),
    ];
    assert_eq!(named(cargo)[..3], expected);
    let tsc = "src/b.ts:8:2 - error TS2304: Cannot find name 'at'.\n";
    assert_eq!(named(tsc), one("src/b.ts", 8, Some(2), Error));
    let python = "Traceback (most recent call last):\n  File \"/w/a.py\", line 3, in at\n    b()\n\
        \x20 File \"/w/b.py\", line 12, in b\n    raise ValueError(1)\nValueError: 1\n";
    let expected = [
        of("/w/a.py", 3, None, Error),
        of("/w/b.py", 12, None, Error),
    ];
    assert_eq!(named(python), expected);
}

/// As Gradle wrote them; the words of Java's compiler are in the person's language.
#[test]
fn what_gradle_says_again_of_an_error_is_a_note() {
    let text = "/w/BadTest.java:4: エラー: 不適合な型\n  int a = \"a\";\n\n\
        FAILURE: Build failed with an exception.\n\n* What went wrong:\n\
        Execution failed for task ':compileTestJava'.\n\
        \x20 /w/BadTest.java:4: エラー: 不適合な型\n\n* Try:\n/w/b.gradle:1: x\n";
    let of = |path: &str, line, bad| (path.to_owned(), line, None, bad);
    let expected = [
        of("/w/BadTest.java", 4, Error),
        of("/w/BadTest.java", 4, Note),
        of("/w/b.gradle", 1, Error),
    ];
    assert_eq!(named(text), expected);
    // One that was not named before is an error.
    let alone = "* What went wrong:\n/w/b.gradle:1: x\n";
    assert_eq!(named(alone), one("/w/b.gradle", 1, None, Error));
}

/// The address of the file `path` as this system writes it, with a drive on Windows, and the path it means.
fn address(path: &str) -> (String, String) {
    let plain = path.replace("%20", " ");
    if cfg!(windows) {
        let plain = plain.replace('/', "\\");
        (format!("file:///C:/{path}"), format!("C:\\{plain}"))
    } else {
        (format!("file:///{path}"), format!("/{plain}"))
    }
}

/// What Gradle wrote of an error of Kotlin's compiler: what it says again is no second error.
#[test]
fn an_error_of_kotlin_s_compiler_in_gradle_counts_once() {
    let (bad, path) = address("w/src/test/kotlin/p/BadTest.kt");
    let text = format!(
        "e: {bad}:5:14 Initializer type mismatch: expected 'Int', actual 'String'.\n\n\
        FAILURE: Build failed with an exception.\n\n* What went wrong:\n\
        Execution failed for task ':compileTestKotlin' (registered by plugin 'org.jetbrains.kotlin.jvm').\n\
        \x20  > Kotlin compiler: INITIALIZER_TYPE_MISMATCH\n\
        \x20        Location: {path}:5\n"
    );
    let errors = named(&text).into_iter().filter(|of| of.3 == Error);
    let expected = one(&path, 5, Some(14), Error);
    assert_eq!(errors.collect::<Vec<_>>(), expected);
}

/// As Maven wrote them; its list of failures names tests, and its own calls are no errors.
#[test]
fn an_error_that_maven_tells_counts_once() {
    let text = "[ERROR] /w/BadTest.java:[4,31] 不適合な型\n[WARNING] /w/A.java:[1,2] old\n\
        [ERROR] Failed to execute goal a.b:c:3.1.0:testCompile on project bad: no\n\
        [ERROR] /w/BadTest.java:[4,31] 不適合な型\n";
    let of = |path: &str, line, column, bad| (path.to_owned(), line, Some(column), bad);
    let expected = [
        of("/w/BadTest.java", 4, 31, Error),
        of("/w/A.java", 1, 2, Warning),
        of("/w/BadTest.java", 4, 31, Note),
    ];
    assert_eq!(named(text), expected);
    let none = "[ERROR]   OneTest.addsBadly:11 in words\n[ERROR]   OneTest.deep expected: x.y:3\n\
        [ERROR] \tat org.x.Fork.fork(Fork.java:747)\n";
    assert_eq!(named(none), []);
}

/// The form is from the previews' drawings, which read the same compiler.
#[test]
fn an_error_of_kotlin_s_compiler_is_a_place() {
    let (card, path) = address("a%20b/src/Card.kt");
    let text = format!("e: {card}:93:9 Unresolved reference: x\nw: /w/A.kt:3:5 Unused\ne: no\n");
    let expected = [
        (path, 93, Some(9), Error),
        ("/w/A.kt".to_owned(), 3, Some(5), Warning),
    ];
    assert_eq!(named(&text), expected);
}

/// Under Maven it writes them so, with the file as an address, and Maven says them again as it ends.
#[test]
fn an_error_of_kotlin_s_compiler_under_maven_is_a_place() {
    let (bad, path) = address("w/a%20b/BadTest.kt");
    let error =
        format!("[ERROR] {bad}:5:14 Initializer type mismatch: expected 'Int', actual 'String'.\n");
    let text = format!(
        "{error}[ERROR] BUILD FAILURE\n[ERROR] Failed to execute goal org.jetbrains.kotlin:kotlin-maven-plugin:2.5.0:test-compile (t) \
         on project ktbad: Compilation failure: Compilation failure: \n{error}"
    );
    let told = |bad| (path.clone(), 5, Some(14), bad);
    assert_eq!(named(&text), [told(Error), told(Note)]);
}

/// None in a package or in Dart itself is a place, and prose that ends as one is none.
#[test]
fn dart_s_calls_are_places_in_files_alone() {
    let (whole, path) = if cfg!(windows) {
        let whole = "#1      main.<anonymous closure> (file:///C:/w/a%20b_test.dart:5:10)";
        (whole, r"C:\w\a b_test.dart")
    } else {
        let whole = "#1      main.<anonymous closure> (file:///w/a%20b_test.dart:5:10)";
        (whole, "/w/a b_test.dart")
    };
    for (call, path) in [
        ("test/a_test.dart 5:10  main.<fn>", "test/a_test.dart"),
        (
            "  a b/(c)_test.dart 5:10       (the test)",
            "a b/(c)_test.dart",
        ),
        (whole, path),
        (r"C:\a b\c_test.dart 5:10  main.<fn>", r"C:\a b\c_test.dart"),
        ("  C:/a/c_test.dart 5:10  (the test)", "C:/a/c_test.dart"),
    ] {
        assert_eq!(named(call), one(path, 5, Some(10), Error), "{call}");
    }
    for call in [
        "package:matcher  expect",
        "package:a/a.dart 5:10  f",
        "dart:async/zone.dart 5:10  f",
        "#0      fail (package:matcher/a.dart:5:10)",
        "see a.dart 5:10 there",
    ] {
        assert_eq!(named(call), [], "{call}");
    }
}

#[test]
fn node_s_calls_are_places_whatever_signs_their_paths_hold() {
    for (call, path) in [
        ("    at f (/w/[id]/(g)/a b.js:5:10)", "/w/[id]/(g)/a b.js"),
        ("      at async f (/w/a.js:5:10) {", "/w/a.js"),
        ("    at /w/a.js:5:10", "/w/a.js"),
        ("    at f (C:\\w\\a.js:5:10)", "C:\\w\\a.js"),
        ("test at [id]/a.test.js:5:10", "[id]/a.test.js"),
    ] {
        assert_eq!(named(call), one(path, 5, Some(10), Error), "{call}");
    }
    for call in [
        "    at f (node:internal/a:5:10)",
        "    at node:internal/a:5:10",
    ] {
        assert_eq!(named(call), [], "{call}");
    }
    let java = "    at a.B.c(B.java:5)";
    assert_eq!(named(java), one("B.java", 5, None, Error));
}

/// As modules name their files. One on another computer is never looked for.
#[test]
fn a_file_address_is_read_as_the_path_it_means() {
    let (drive, root) = if cfg!(windows) {
        ("/C:", r"C:\")
    } else {
        ("", "/")
    };
    for (written, path) in [
        ("w/a.mjs", ["w", "a.mjs"]),
        ("w/a%20b.ts", ["w", "a b.ts"]),
        ("w/%5Bid%5D.js", ["w", "[id].js"]),
        ("w/[id].js", ["w", "[id].js"]),
        ("%E6%97%A5/100%25.js", ["日", "100%.js"]),
    ] {
        let path = format!("{root}{}", path.join(std::path::MAIN_SEPARATOR_STR));
        for call in [
            format!("    at f (file://{drive}/{written}:5:10)"),
            format!("    at file://{drive}/{written}:5:10"),
        ] {
            assert_eq!(named(&call), one(&path, 5, Some(10), Error), "{call}");
        }
    }
    for written in [
        "host/w/a.js",
        "localhost/w/a.js",
        "/w/a%2Fb.js",
        "/w/..%2Fb.js",
        "/w/a%0Ab.js",
        "/w/%FF.js",
        "/w/%zz.js",
        "/w/../a.js",
        "/w/a.js?x",
    ] {
        let call = format!("    at f (file://{written}:5:10)");
        assert_eq!(named(&call), [], "{call}");
    }
}

#[test]
fn rustc_s_places_are_as_bad_as_the_line_that_heads_them() {
    let text = "warning: unused variable: `x`\n  --> a/src/lib.rs:3:9\n   |\n\
        error[E0308]: mismatched types\n  --> a/src/lib.rs:12:23\n   |\n\
        note: function defined here\n  --> my crate/src/b.rs:1:8\n\
        \x20 ::: a/src/c.rs:7:1\n\
        error: could not compile `a` (lib) due to 1 previous error\n";
    assert_eq!(
        named(text),
        [
            ("a/src/lib.rs".into(), 3, Some(9), Warning),
            ("a/src/lib.rs".into(), 12, Some(23), Error),
            ("my crate/src/b.rs".into(), 1, Some(8), Note),
            ("a/src/c.rs".into(), 7, Some(1), Note),
        ]
    );
    let words: Vec<(String, RunSeverity)> = (read(text).words.into_iter())
        .map(|(range, bad)| (text[range].to_owned(), bad))
        .collect();
    let word = |word: &str, bad| (word.to_owned(), bad);
    assert_eq!(
        words,
        [
            word("warning", Warning),
            word("error", Error),
            word("error", Error)
        ]
    );
}

#[test]
fn a_test_s_failure_names_its_line() {
    for (line, expected) in [
        (
            "thread 'tests::adds' (4) panicked at a/src/lib.rs:6:17:",
            one("a/src/lib.rs", 6, Some(17), Error),
        ),
        (
            "    s_test.go:5: got 3, want 4",
            one("s_test.go", 5, None, Error),
        ),
        (
            "    at TestContext.<anonymous> (file.test.js:2:26)",
            one("file.test.js", 2, Some(26), Error),
        ),
        (
            "  test/a_test.rb:4:in 'test_adds'",
            one("test/a_test.rb", 4, None, Error),
        ),
        (
            "AFail: [test/a_test.rb:4]",
            one("test/a_test.rb", 4, None, Error),
        ),
    ] {
        assert_eq!(named(line), expected, "{line}");
    }
}

#[test]
fn a_compiler_s_line_says_how_bad_it_is() {
    for (line, expected) in [
        (
            "x.c:1:24: error: expected ';'",
            one("x.c", 1, Some(24), Error),
        ),
        (
            "x.c:1:24: fatal error: no such file",
            one("x.c", 1, Some(24), Error),
        ),
        ("x.c:2:5: warning: unused", one("x.c", 2, Some(5), Warning)),
        ("./x.c:3: note: declared here", one("./x.c", 3, None, Note)),
        (
            "/w/my app/A.swift:3:7: error: no",
            one("/w/my app/A.swift", 3, Some(7), Error),
        ),
        (
            "Assertion failed: (a == b), function main, file my app/x.c, line 3.",
            one("my app/x.c", 3, None, Error),
        ),
        (
            "make: *** [Makefile:2: all] Error 1",
            one("Makefile", 2, None, Error),
        ),
    ] {
        assert_eq!(named(line), expected, "{line}");
    }
}

#[test]
fn a_time_an_address_and_a_count_are_no_places() {
    for line in [
        "12:30:45 started",
        "2026-12-26T12:30:45Z",
        "listening on http://localhost:8080/",
        "127.0.0.1:9000 refused",
        "localhost:3000",
        "ratio 3:4, passed:12",
        "a.rs:0:1",
        "a.rs:12x",
        "std::vec::Vec",
    ] {
        assert_eq!(named(line), [], "{line}");
    }
}

#[test]
fn a_line_with_several_places_names_them_in_order() {
    assert_eq!(
        named("a.go:1:2 then b.go:3\n"),
        [
            ("a.go".into(), 1, Some(2), Error),
            ("b.go".into(), 3, None, Error)
        ]
    );
}

#[test]
fn a_run_that_names_places_without_end_gives_a_bounded_number_and_its_errors_too() {
    let warnings = "x.c:1:1: warning: w\n".repeat(MAX_FOUND + 50);
    let mut out = RunText::default();
    let mut reader = Reader::default();
    reader.read(&warnings, &mut out);
    reader.read("y.c:9:9: error: e\n", &mut out);
    assert_eq!(out.places.len(), MAX_FOUND + 1);
    assert_eq!(out.places.last().unwrap().path, "y.c");
    assert!(out.words.len() <= MAX_FOUND);
}

#[test]
fn only_the_start_of_a_long_line_is_read() {
    let text = "é".repeat(MAX_LINE) + " a.rs:3:4\nb.rs:5\n";
    assert_eq!(named(&text), one("b.rs", 5, None, Error));
}

proptest! {
    /// Whatever a program writes, each place lies in the text, in order, and a cut at a line's
    /// start loses and moves none.
    #[test]
    fn places_lie_in_the_text_and_a_split_keeps_them(
        lines in proptest::collection::vec("[ a-c/.:0-9é>-]{0,24}", 0..12),
        cut in 0usize..12,
    ) {
        let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
        let whole = read(&text);
        let mut last = 0;
        for place in &whole.places {
            let range = place.range.clone().unwrap();
            prop_assert!(range.start >= last && range.end <= text.len());
            last = range.end;
        }
        let at = lines.iter().take(cut).map(|line| line.len() + 1).sum::<usize>();
        let mut rest = whole.clone();
        let front = split_front(&mut rest, at);
        prop_assert_eq!(front.text.clone() + &rest.text, text);
        prop_assert_eq!(front.places.len() + rest.places.len(), whole.places.len());
        for (part, from) in [(&front, 0), (&rest, at)] {
            for place in &part.places {
                let range = place.range.clone().unwrap();
                let moved = Some(range.start + from..range.end + from);
                prop_assert!(whole.places.iter().any(|p| p.range == moved));
                prop_assert!(part.text[range].starts_with(&place.path));
            }
        }
    }
}

/// XCTest says where a test was skipped as it says where one failed.
#[test]
fn a_skipped_test_of_swift_s_is_no_error() {
    let failed = "/w/p/Tests/T/a b.swift:9: error: -[T.A testA] : XCTAssertTrue failed\n";
    assert_eq!(named(failed), one("/w/p/Tests/T/a b.swift", 9, None, Error));
    for name in ["-[T.A testLater]", "A.testLater"] {
        let skipped = format!("/w/p/Tests/T/a.swift:15: {name} : Test skipped - not yet\n");
        assert_eq!(named(&skipped), one("/w/p/Tests/T/a.swift", 15, None, Note));
    }
    let issue = "✘ Test each(_:) recorded an issue with 1 argument n → 2 at a.swift:15:53: Expectation failed\n";
    assert_eq!(named(issue), one("a.swift", 15, Some(53), Error));
}
