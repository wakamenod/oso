//! The tests of a CMake project, in the running app (ADR 0361, step 9).
//!
//! Must not depend on: a CMake or a compiler installed. A script that a dev build takes from `OSO_DEV_CMAKE`
//! stands in for `cmake` and `ctest`, and no language server starts.

use super::super::config::set_mode;
use super::{Flow, TESTS, windows};

const FILE: &str = "#include <assert.h>\nint main(void) {\n  assert(1 == 2);\n  return 0;\n}\n";

/// What `ctest` writes for one test that failed.
const FAILED: &str = "Test project /w/build\n    Start 1: sums\n\
    1/1 Test #1: sums ...Subprocess aborted***Exception:   0.38 sec\n\
    Assertion failed: (1 == 2), function main, file sums.c, line 3.\n\n\n\
    0% tests passed, 1 tests failed out of 1\n";

/// The build runs, then the tests, and the failure is gone to. A build that fails runs no test.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_cmake_project_is_built_and_then_its_tests_run() {
    let manual = |_: &std::path::Path| "[lsp]\nstart = \"manual\"\n".to_owned();
    let mut flow = Flow::with_config("run-tests-cmake", true, manual);
    let at = flow.scratch.path().display().to_string();
    flow.scratch.write("failed", FAILED.as_bytes());
    let script = format!(
        "#!/bin/sh\necho \"$*\" >> '{at}/asked'\n\
         case $1 in --build) [ ! -e '{at}/broken' ]; exit;; esac\ncat '{at}/failed'\nexit 8\n"
    );
    let cmake = flow.scratch.write("bin/cmake", script.as_bytes());
    set_mode(&cmake, 0o755);
    flow.scratch.write("shop/CMakeLists.txt", b"");
    let cache = format!(
        "CMAKE_GENERATOR:INTERNAL=Unix Makefiles\nCMAKE_HOME_DIRECTORY:INTERNAL={at}/shop\n"
    );
    flow.scratch
        .write("shop/build/CMakeCache.txt", cache.as_bytes());
    flow.visit("shop/t/sums.c", FILE);
    let (build, tests) = ("--build build", "--test-dir build --output-on-failure");
    flow.shows("C-c c a", &format!("cmake {build} && ctest {tests}"));
    flow.app.send_keys("RET");
    flow.ran(&[build, tests]);
    flow.app
        .wait_for("the run's window", |state| windows(state) == 2);
    // The failures take the output's place only once the run has ended; a cursor moved in it before keeps it.
    flow.app.send_keys("C-x o");
    flow.app
        .wait_for("the run's end", |state| state["buffer"]["name"] == TESTS);
    flow.app.send_keys("C-x o");
    flow.app.send_keys("M-<");
    flow.app.send_keys("C-x `");
    flow.at("the failure's line", "sums.c", 2);
    flow.app.send_keys("C-x o");
    flow.app
        .wait_for("the failures", |state| state["buffer"]["name"] == TESTS);
    flow.app.send_keys("C-x o");
    flow.at("the code again", "sums.c", 2);
    flow.scratch.write("broken", b"");
    flow.app.send_keys("C-c c a");
    flow.ran(&[build, tests, build]);
    // The stand-in looks for that file after it said that it was asked.
    flow.app
        .wait_for("the end", |state| state["modeline"].is_null());
    // The next run shows that no test followed that one.
    std::fs::remove_file(flow.scratch.path().join("broken")).unwrap();
    flow.app.send_keys("C-c c a");
    flow.ran(&[build, tests, build, build, tests]);
}
