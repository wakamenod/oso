//! The tests of a Swift package, in the running app (ADR 0361, step 7).
//!
//! Must not depend on: a Swift installed. A script that a dev build takes from `OSO_DEV_SWIFT` stands in for
//! it, and no language server starts.

use super::super::config::set_mode;
use super::{Flow, TESTS, windows};

const FILE: &str = "import Testing\n\n@Suite struct ATests {\n  @Test func adds() {}\n}\n\n\
    extension ATests {\n  @Test func sums() {\n    #expect(1 == 2)\n  }\n}\n";

/// What Swift 6.4.4 writes for one test that failed.
const FAILED: &str = "◇ Test run started.\n◇ Suite ATests started.\n◇ Test sums() started.\n\
    ✘ Test sums() recorded an issue at ATests.swift:9:5: Expectation failed: 1 == 2\n\
    ↳ 1 == 2 → false\n✘ Test sums() failed after 0.001 seconds with 1 issue.\n\
    ✘ Suite ATests failed after 0.001 seconds with 1 issue.\n\
    ✘ Test run with 1 test in 1 suite failed after 0.001 seconds with 1 issue.\n";

/// The test at the cursor, in an extension of its suite, runs by its whole name, and its failure, whose file has
/// no directory in the output, is gone to.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_swift_package_s_test_runs_by_its_name_and_its_failure_is_gone_to() {
    let manual = |_: &std::path::Path| "[lsp]\nstart = \"manual\"\n".to_owned();
    let mut flow = Flow::with_config("run-tests-swift", true, manual);
    let at = flow.scratch.path().display().to_string();
    flow.scratch.write("failed", FAILED.as_bytes());
    let script = format!("#!/bin/sh\necho \"$*\" >> '{at}/asked'\ncat '{at}/failed'\nexit 1\n");
    let swift = flow.scratch.write("bin/swift", script.as_bytes());
    set_mode(&swift, 0o755);
    flow.scratch.write("shop/Package.swift", b"");
    flow.visit("shop/Tests/AppTests/ATests.swift", FILE);
    flow.app.send_keys("M->");
    let filter = r"^AppTests\.ATests/sums(\(|$)";
    flow.shows("C-c c t", &format!("swift test --filter '{filter}'"));
    flow.app.send_keys("RET");
    flow.ran(&[&format!("test --filter {filter}")]);
    flow.app
        .wait_for("the run's window", |state| windows(state) == 2);
    // Its cursor moves only once the run has ended: until then the key below would move it in the
    // output, which would then stay in place of the failures.
    flow.app.send_keys("C-x o");
    flow.app
        .wait_for("the run's end", |state| state["buffer"]["name"] == TESTS);
    flow.app.send_keys("C-x o");
    flow.app.send_keys("M-<");
    flow.app.send_keys("C-x `");
    flow.at("the failure's line", "ATests.swift", 8);
    flow.app.send_keys("C-x o");
    flow.app
        .wait_for("the failures", |state| state["buffer"]["name"] == TESTS);
}
