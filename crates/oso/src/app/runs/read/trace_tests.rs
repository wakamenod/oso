//! Tests of the calls that lead to a failure, and of the directory a tool said it is in (ADR
//! 0361, step 2). The outputs are what Python 3.15.2, Node 26.5.0, Ruby 2.6.10, Go 1.27.1, Java
//! 26.0.1, rustc 1.96.0 and Apple's make 3.81 and cc wrote on small projects, with the paths made
//! plain.
//!
//! Must not depend on: the file system, threads or processes.

use oso_core::editor::RunSeverity::{self, Error, Note};
use oso_core::editor::RunText;
use proptest::prelude::*;

use super::super::Reader;
use super::{MAX_CALLS, MAX_DIRECTORIES};

/// A place as `PATH:LINE`, how bad it is, and the number of its failure and whether the last
/// call failed.
type Named = (String, RunSeverity, Option<(usize, bool)>);

fn read(text: &str) -> RunText {
    let mut out = RunText::default();
    Reader::default().read(text, &mut out);
    out
}

fn named(text: &str) -> Vec<Named> {
    (read(text).places.into_iter())
        .map(|of| {
            let trace = of.trace.map(|trace| (trace.number, trace.last));
            (format!("{}:{}", of.path, of.line), of.severity, trace)
        })
        .collect()
}

fn call(place: &str, trace: usize, last: bool) -> Named {
    (place.to_owned(), Error, Some((trace, last)))
}

fn note(place: &str) -> Named {
    (place.to_owned(), Note, None)
}

#[test]
fn python_tells_the_call_that_failed_last_and_a_syntax_error_stands_alone() {
    let text = "ERROR: test_price (test_cart.T.test_price)\n\
        ----------------------------------------------------------------------\n\
        Traceback (most recent call last):\n\
        \x20 File \"/w/test_cart.py\", line 7, in test_price\n\
        \x20   self.assertEqual(cart.price(\"three\"), 3)\n\
        \x20                    ~~~~~~~~~~^^^^^^^^^\n\
        \x20 File \"/w/my app/cart.py\", line 2, in price\n\
        \x20   return int(x)\n\
        ValueError: invalid literal for int() with base 10: 'three'\n\n\
        Traceback (most recent call last):\n\
        \x20 File \"<frozen runpy>\", line 198, in _run\n\
        \x20 File \"/w/test_cart.py\", line 10, in test_two\n\
        \x20   self.assertEqual(1, 2)\n\
        AssertionError: 1 != 2\n\
        \x20 File \"/w/bad.py\", line 1\n\
        \x20   def f(:\n\
        SyntaxError: invalid syntax\n";
    assert_eq!(
        named(text),
        [
            call("/w/test_cart.py:7", 1, true),
            call("/w/my app/cart.py:2", 1, true),
            call("/w/test_cart.py:10", 2, true),
            ("/w/bad.py:1".to_owned(), Error, None),
        ]
    );
}

#[test]
fn node_and_java_tell_it_first_and_a_cause_is_of_the_same_failure() {
    let node = "TypeError: Cannot read properties of undefined (reading 'z')\n\
        \x20   at price (/w/js/cart.js:1:32)\n\
        \x20   at run (/w/js/a.js:2:18)\n\
        \x20   at node:internal/main/run_main_module:33:47\n";
    let calls = named(node);
    assert_eq!(calls[0], call("/w/js/cart.js:1", 1, false));
    assert_eq!(calls[1], call("/w/js/a.js:2", 1, false));
    let java = "Exception in thread \"main\" java.lang.IllegalStateException: price\n\
        \tat shop.Cart.price(Cart.java:7)\n\
        \tat shop.Main.main(Main.java:4)\n\
        Caused by: java.lang.NumberFormatException: For input string: \"x\"\n\
        \tat java.base/java.lang.Integer.parseInt(Integer.java:565)\n\
        \tat shop.Cart.price(Cart.java:5)\n\
        \t... 1 more\n\
        done\n\
        \tat shop.Main.other(Main.java:9)\n";
    assert_eq!(
        named(java),
        [
            call("Cart.java:7", 1, false),
            call("Main.java:4", 1, false),
            call("Integer.java:565", 1, false),
            call("Cart.java:5", 1, false),
            call("Main.java:9", 2, false),
        ]
    );
}

#[test]
fn ruby_and_go_tell_it_first_and_a_goroutine_that_waits_is_a_note() {
    let ruby = "/w/rb/cart.rb:2:in `fetch': key not found: :p (KeyError)\n\
        \tfrom /w/rb/cart.rb:2:in `price'\n\
        \tfrom a.rb:3:in `run'\n";
    assert_eq!(
        named(ruby),
        [
            call("/w/rb/cart.rb:2", 1, false),
            call("/w/rb/cart.rb:2", 1, false),
            call("a.rb:3", 1, false),
        ]
    );
    let go = "panic: runtime error: index out of range [3] with length 0\n\n\
        goroutine 1 [running]:\n\
        shop/sub.At(...)\n\
        \t/w/go/sub/s.go:2\n\
        main.main()\n\
        \t/w/go/main.go:4 +0x20\n\n\
        goroutine 7 [select]:\n\
        main.wait()\n\
        \t/w/go/wait.go:9 +0x44\n\n\
        sub/b.go:2:23: undefined: y\n";
    assert_eq!(
        named(go),
        [
            call("/w/go/sub/s.go:2", 1, false),
            call("/w/go/main.go:4", 1, false),
            note("/w/go/wait.go:9"),
            ("sub/b.go:2".to_owned(), Error, None),
        ]
    );
}

#[test]
fn a_rust_backtrace_s_calls_are_notes_beside_the_panic_s_line() {
    let text = "thread 'main' (4) panicked at m.rs:1:30:\n\
        index out of bounds: the len is 1 but the index is 9\n\
        stack backtrace:\n\
        \x20  3: m::price\n\
        \x20            at ./m.rs:1:30\n\
        \x20  4: m::main\n\
        \x20            at ./m.rs:2:28\n\
        note: Some details are omitted\n\
        thread 'b' (5) panicked at n.rs:7:1:\n";
    assert_eq!(
        named(text),
        [
            ("m.rs:1".to_owned(), Error, None),
            note("./m.rs:1"),
            note("./m.rs:2"),
            ("n.rs:7".to_owned(), Error, None),
        ]
    );
}

#[test]
fn what_includes_a_file_is_a_note_and_a_place_has_the_directory_make_said() {
    let text = "make: Entering directory `/w/mk'\n\
        make[1]: Entering directory '/w/mk/lib'\n\
        In file included from x.c:1:\n\
        ./x.h:1:22: error: use of undeclared identifier 'z'\n\
        make[1]: Leaving directory '/w/mk/lib'\n\
        y.c:2:22: error: use of undeclared identifier 'y'\n\
        make: Leaving directory `/w/mk'\n\
        z.c:3:1: error: no\n";
    let places: Vec<_> = (read(text).places.into_iter())
        .map(|of| (of.path, of.severity, of.directory))
        .collect();
    let place = |path: &str, bad, at: Option<&str>| (path.to_owned(), bad, at.map(Into::into));
    assert_eq!(
        places,
        [
            place("x.c", Note, Some("/w/mk/lib")),
            place("./x.h", Error, Some("/w/mk/lib")),
            place("y.c", Error, Some("/w/mk")),
            place("z.c", Error, None),
        ]
    );
    assert!(
        read("remake: Leaving directory 'x'\na.c:1: error: e\n").places[0]
            .directory
            .is_none()
    );
}

#[test]
fn calls_and_directories_without_end_are_bounded() {
    let calls = named(&"    at f (a.js:1:1)\n".repeat(MAX_CALLS + 5));
    let counted = calls.iter().filter(|(_, bad, _)| *bad == Error).count();
    assert_eq!((calls.len(), counted), (MAX_CALLS + 5, MAX_CALLS));
    let mut told = super::Told::default();
    for _ in 0..MAX_DIRECTORIES + 5 {
        told.line("make: Entering directory '/w'");
    }
    assert_eq!(told.directories.len(), MAX_DIRECTORIES);
}

proptest! {
    /// Whatever a program writes, a failure's calls are numbered in order, and reading it in
    /// pieces reads the same.
    #[test]
    fn traces_are_in_order_and_the_same_in_pieces(
        lines in proptest::collection::vec(
            prop_oneof![
                Just("Traceback (most recent call last):"),
                Just("  File \"a.py\", line 3, in f"),
                Just("    at f (a.js:1:2)"),
                Just("\tfrom a.rb:3:in `run'"),
                Just("goroutine 1 [running]:"),
                Just("#0      f (file:///C:/w/a.dart:1:2)"),
                Just("  test/a.dart 5:7  main.<fn>"),
                Just("package:matcher  expect"),
                Just("stack backtrace:"),
                Just("make: Entering directory 'é'"),
                Just("make: Leaving directory 'é'"),
                Just("a.c:1:2: error: e"),
                Just(""),
            ],
            0..24,
        ),
        cut in 0usize..24,
    ) {
        let text = |lines: &[&str]| lines.iter().map(|line| format!("{line}\n")).collect::<String>();
        let whole = read(&text(&lines));
        let numbers: Vec<usize> = (whole.places.iter())
            .filter_map(|place| Some(place.trace?.number))
            .collect();
        prop_assert!(numbers.is_sorted());
        let (first, rest) = lines.split_at(cut.min(lines.len()));
        let (mut reader, mut out) = (Reader::default(), RunText::default());
        reader.read(&text(first), &mut out);
        reader.read(&text(rest), &mut out);
        prop_assert_eq!(out, whole);
    }
}
