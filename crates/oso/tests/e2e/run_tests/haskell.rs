//! The tests of a Haskell package, in the running app (ADR 0361, step 7c).
//!
//! Must not depend on: a Haskell installed. A script that a dev build takes from `OSO_DEV_CABAL` stands in for
//! Cabal, and no language server starts.

use super::super::config::set_mode;
use super::{Flow, TESTS, windows};

const FILE: &str = "module ASpec where\n\nimport Test.Hspec\n\nspec :: Spec\nspec =\n  describe \"add\" $ do\n    \
    it \"adds two\" $ 1 `shouldBe` 1\n    it \"adds more\" $\n      1 `shouldBe` 2\n";

const PACKAGE: &str = "name: lib\nversion: 0.1\n\ntest-suite spec\n  hs-source-dirs: test\n  main-is: Spec.hs\n  \
    build-depends: base, hspec\n";

/// What Cabal 3.16 and hspec 2.11 write for one test that failed.
const FAILED: &str = "Building test suite 'spec' for lib-0.1...\nRunning 1 test suites...\nTest suite spec: RUNNING...\n\n\
    A\n  add\n    adds more [\u{2718}]\n\nFailures:\n\n  test/ASpec.hs:10:9: \n  1) A.add adds more\n       \
    expected: 2\n        but got: 1\n\n  To rerun use: --match \"/A/add/adds more/\" --seed 1\n\n\
    Finished in 0.0004 seconds\n1 example, 1 failure\nTest suite spec: FAIL\n";

/// The test at the cursor runs in its suite by its name and its group's, from the project's directory, and its
/// failure, whose path is from the package's, is gone to.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_haskell_package_s_test_runs_by_its_name_and_its_failure_is_gone_to() {
    let manual = |_: &std::path::Path| "[lsp]\nstart = \"manual\"\n".to_owned();
    let mut flow = Flow::with_config("run-tests-haskell", true, manual);
    let at = flow.scratch.path().display().to_string();
    flow.scratch.write("failed", FAILED.as_bytes());
    let script = format!("#!/bin/sh\necho \"$*\" >> '{at}/asked'\ncat '{at}/failed'\nexit 1\n");
    let cabal = flow.scratch.write("bin/cabal", script.as_bytes());
    set_mode(&cabal, 0o755);
    flow.scratch.write("shop/cabal.project", b"packages: lib\n");
    flow.scratch.write("shop/lib/lib.cabal", PACKAGE.as_bytes());
    flow.visit("shop/lib/test/ASpec.hs", FILE);
    flow.app.send_keys("M->");
    flow.app.send_keys("C-p");
    let details = "--test-show-details=direct";
    let (option, name) = ("--test-option=--match", "--test-option=/add/adds more/");
    flow.shows(
        "C-c c t",
        &format!("cabal test '{details}' lib:test:spec '{option}' '{name}'"),
    );
    flow.app.send_keys("RET");
    flow.ran(&[&format!("test {details} lib:test:spec {option} {name}")]);
    flow.app
        .wait_for("the output's window", |state| windows(state) == 2);
    // The failures take the output's place at the run's end, and not once a key has moved in the output.
    flow.app.send_keys("C-x o");
    flow.app
        .wait_for("the failures", |state| state["buffer"]["name"] == TESTS);
    flow.app.send_keys("C-x o");
    flow.app.send_keys("M-<");
    flow.app.send_keys("C-x `");
    flow.at("the failure's line", "ASpec.hs", 9);
    flow.app.send_keys("C-x o");
    flow.app
        .wait_for("the failures", |state| state["buffer"]["name"] == TESTS);
}
