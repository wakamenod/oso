//! The tests of a dune project, in the running app (ADR 0361, step 10b).
//!
//! Must not depend on: an OCaml installed. A script in the project's own switch stands in for dune, and no
//! language server starts.

use super::super::config::set_mode;
use super::{Flow, TESTS, windows};

const FILE: &str = "let two () = Alcotest.(check int) \"sum\" 4 (2 + 2)\nlet more () =\n  \
    Alcotest.(check ~pos:__POS__ int) \"sum\" 5 (2 + 2)\n\nlet () =\n  Alcotest.run \"lib\"\n    \
    [ (\"add\", [ Alcotest.test_case \"two\" `Quick two; Alcotest.test_case \"more\" `Quick more ]) ]\n";

/// What dune 3.25.0 and alcotest 1.10.2 write for one test that failed.
const FAILED: &str = "Testing `lib'.\nThis run has ID `BF9X5RT0'.\n\n  \
    [OK]          add          0   two.\n  [FAIL]        add          1   more.\n\n\
    \u{250c}\u{2500}\u{2500}\u{2510}\n\u{2502} [FAIL]        add          1   more. \u{2502}\n\u{2514}\u{2500}\u{2500}\u{2518}\n\
    File \"test/a.ml\", line 3, character 2:\nFAIL sum\n\n   Expected: `5'\n   Received: `4'\n \u{2500}\u{2500}\n\n\
    1 failure! in 0.001s. 2 tests run.\n";

/// A project with a switch whose dune notes what it was asked and writes `told`, visiting its file of tests at the last.
fn visiting(name: &str, told: &str) -> Flow {
    let manual = |_: &std::path::Path| "[lsp]\nstart = \"manual\"\n".to_owned();
    let mut flow = Flow::with_config(name, true, manual);
    let at = flow.scratch.path().display().to_string();
    flow.scratch.write("failed", told.as_bytes());
    let script = format!(
        "#!/bin/sh\necho \"$* $ALCOTEST_SHOW_ERRORS\" >> '{at}/asked'\ncat '{at}/failed'\nexit 1\n"
    );
    let dune = flow.scratch.write("shop/_opam/bin/dune", script.as_bytes());
    for directory in ["shop", "shop/_opam", "shop/_opam/bin"] {
        set_mode(&flow.scratch.path().join(directory), 0o755);
    }
    set_mode(&dune, 0o755);
    flow.scratch
        .write("shop/dune-project", b"(lang dune 3.22)\n");
    flow.visit("shop/test/a.ml", FILE);
    flow.app.send_keys("M->");
    flow.app.send_keys("C-p");
    flow
}

/// The test at the cursor runs its whole file, by the switch's dune and with what alcotest is told by variables; its
/// failure is gone to.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_dune_project_s_file_of_tests_runs_and_its_failure_is_gone_to() {
    let mut flow = visiting("run-tests-ocaml", FAILED);
    let words = "test --root . --force test/a.ml";
    flow.shows("C-c c t", &format!("_opam/bin/dune {words}"));
    flow.app.send_keys("RET");
    flow.ran(&[&format!("{words} true")]);
    flow.app
        .wait_for("the output's window", |state| windows(state) == 2);
    flow.app.send_keys("C-x o");
    flow.app
        .wait_for("the failures", |state| state["buffer"]["name"] == TESTS);
    flow.app.send_keys("C-x o");
    flow.app.send_keys("M-<");
    flow.app.send_keys("C-x `");
    flow.at("the failure's line", "a.ml", 2);
}

/// With a `dune` file that says which program the test is in, it runs alone by its number, and a run of another
/// is no result of it (step 10c).
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn one_test_of_alcotest_s_runs_alone_and_another_is_told() {
    let other = "Testing `lib'.\n\n  [OK]          add          0   two.\n  \
        [SKIP]        add          1   more.\n\nTest Successful in 0.000s. 1 test run.\n";
    let mut flow = visiting("run-tests-alcotest", other);
    flow.scratch
        .write("shop/test/dune", b"(test (name a) (libraries alcotest))\n");
    // Both tests are on this line: past the second one.
    flow.app.send_keys("C-e");
    let words = "exec --root . ./test/a.exe -- test";
    flow.shows("C-c c t", &format!("_opam/bin/dune {words} '^add$' 1"));
    flow.app.send_keys("RET");
    flow.ran(&[&format!("{words} ^add$ 1 true")]);
    flow.app
        .wait_for("the output's window", |state| windows(state) == 2);
    flow.app.send_keys("C-x o");
    flow.app.wait_for("why it is no result", |state| {
        state["buffer"]["name"] == TESTS
    });
}
