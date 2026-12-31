//! The tests of an Xcode project by the person's own command, in the running app (ADR 0361, step 9b).
//!
//! Must not depend on: an Xcode installed. The stand-in for `cargo` is what the command names, and writes what
//! `xcodebuild` does; no language server starts.

use super::super::config::set_mode;
use super::{Flow, TESTS, windows};

const FILE: &str = "import Testing\n\n@Suite struct ATests {\n  @Test func adds() {}\n  \
    @Test(arguments: [1, 2]) func each(_ n: Int) {}\n}\n\n\
    final class OldTests: XCTestCase {\n  func testSums() {\n    XCTAssertEqual(1, 2)\n  }\n}\n";

/// What Xcode 27.3 writes for a crash: it starts again, and the last counts have no failure.
const CRASHED: &str = "Test Suite 'Selected tests' started at 2026-12-31 17:34:09.345.\n\
    Test Case '-[ShopTests.OldTests testSums]' started.\n\
    ShopTests/ATests.swift:10: Fatal error: ends here\n\
    Restarting after unexpected exit, crash, or test timeout; summary will include totals from previous launches.\n\
    Test Suite 'Selected tests' started at 2026-12-31 17:34:30.790.\n\
    Test Case '-[ShopTests.OldTests testMore]' started.\n\
    Test Case '-[ShopTests.OldTests testMore]' passed (0.001 seconds).\n\
    Test Suite 'Selected tests' passed at 2026-12-31 17:34:30.792.\n\
    \t Executed 1 test, with 0 failures (0 unexpected) in 0.000 (0.000) seconds\n\
    Testing failed:\n** TEST FAILED **\n";

/// With no command for all of them, oso says where it goes. A test runs by the name that Xcode has for it, or not at all, and a
/// crash shows as a failure.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_xcode_project_s_tests_run_by_the_person_s_command_alone() {
    let mut flow = Flow::with_config("run-tests-xcode", true, |at| {
        format!(
            "[lsp]\nstart = \"manual\"\n\n[run.projects.\"{}/shop\"]\n\
             at-point = [\"cargo\", \"-only-testing:ShopTests/{{test}}\"]\nreads = \"xcodebuild\"\n",
            at.display()
        )
    });
    let at = flow.scratch.path().display().to_string();
    flow.scratch.write("crashed", CRASHED.as_bytes());
    let script = format!("#!/bin/sh\necho \"$*\" >> '{at}/asked'\ncat '{at}/crashed'\nexit 65\n");
    let cargo = flow.scratch.write("bin/cargo", script.as_bytes());
    set_mode(&cargo, 0o755);
    std::fs::remove_file(flow.scratch.path().join("shop/Cargo.toml")).unwrap();
    flow.scratch
        .write("shop/Shop.xcodeproj/project.pbxproj", b"");
    flow.visit("shop/ShopTests/ATests.swift", FILE);
    flow.says_to(
        "C-c c a",
        "need a command of yours, [run.projects] in config.toml",
    );

    flow.app.send_keys("M-g g 5 RET");
    flow.says_to(
        "C-c c t",
        "does not know how Xcode names a test with arguments",
    );
    flow.app.send_keys("M-g g 4 RET");
    flow.shows("C-c c t", "cargo '-only-testing:ShopTests/ATests/adds()'");
    flow.app.send_keys("C-g M-g g 1 0 RET");
    flow.shows("C-c c t", "cargo -only-testing:ShopTests/OldTests/testSums");
    flow.app.send_keys("RET");
    flow.ran(&["-only-testing:ShopTests/OldTests/testSums"]);
    flow.app
        .wait_for("the run's window", |state| windows(state) == 2);
    flow.app.send_keys("C-x o");
    flow.app.wait_for("the failures", |state| {
        state["buffer"]["name"] == TESTS && state["cursor"]["row"] == 3
    });
}
