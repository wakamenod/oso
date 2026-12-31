//! The tests of a CMake project, in the running app (ADR 0361, step 9).
//!
//! Must not depend on: a CMake or a compiler installed. A script that a dev build takes from `OSO_DEV_CMAKE`
//! stands in for `cmake` and `ctest`, and no language server starts.

use std::time::{Duration, SystemTime};

use serde_json::Value;

use super::super::config::set_mode;
use super::restart::restarted;
use super::{Flow, TESTS, asks, windows};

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
        "CMAKE_CACHEFILE_DIR:INTERNAL={at}/shop/build\nCMAKE_GENERATOR:INTERNAL=Unix Makefiles\n\
         CMAKE_HOME_DIRECTORY:INTERNAL={at}/shop\n"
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

/// Writes the cache of the build `name` of the project `shop`, set up for the directory `source` and written `age` ago.
fn set_up(flow: &Flow, name: &str, source: &str, age: Duration) {
    let shop = flow.scratch.path().join("shop").canonicalize().unwrap();
    let (at, source) = (shop.join(name), shop.join(source));
    let cache = format!(
        "CMAKE_BUILD_TYPE:STRING=Debug\nCMAKE_CACHEFILE_DIR:INTERNAL={}\n\
         CMAKE_GENERATOR:INTERNAL=Ninja\nCMAKE_HOME_DIRECTORY:INTERNAL={}\n",
        at.display(),
        source.display(),
    );
    let cache = (flow.scratch).write(&format!("shop/{name}/CMakeCache.txt"), cache.as_bytes());
    let cache = std::fs::File::options().write(true).open(cache).unwrap();
    cache.set_modified(SystemTime::now() - age).unwrap();
}

/// The command that makes the build `name` and runs its tests.
fn command(name: &str) -> String {
    format!("cmake --build {name} && ctest --test-dir {name} --output-on-failure")
}

/// What the stand-in writes for that command: where each program ran, and its words.
fn asked_for(name: &str) -> [String; 2] {
    [
        format!("shop: --build {name}"),
        format!("shop: --test-dir {name} --output-on-failure"),
    ]
}

/// Asks for all of the tests with `keys` and waits until the prompt has just the commands of `builds`, in that order.
fn lists(flow: &mut Flow, keys: &str, builds: &[&str]) {
    let wanted: Vec<Value> = builds.iter().map(|name| command(name).into()).collect();
    flow.app.send_keys(keys);
    flow.app.wait_for("the builds", |state| {
        let rows = &state["prompts"][0]["completion"]["rows"];
        rows.as_array().is_some_and(|rows| *rows == wanted)
    });
}

/// Waits until the stand-ins ran the builds of `builds` and their tests, and nothing else, and the last run ended.
fn ran(flow: &mut Flow, builds: &[&str]) {
    let runs: Vec<String> = builds.iter().flat_map(|name| asked_for(name)).collect();
    flow.ran(&runs.iter().map(String::as_str).collect::<Vec<_>>());
    let state = flow
        .app
        .wait_for("the end", |state| state["modeline"].is_null());
    assert!(!asks(&state), "the builds show again: {state}");
}

/// The person picks one of several builds. It and its own tests run from then on with no question, also after a
/// restart, until they ask for the list or the build is gone. One set up for another directory is never listed.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_build_that_the_person_picks_is_made_and_tested_until_it_is_gone() {
    const PICKED: &str = "cmake-build-debug";
    let manual = |_: &std::path::Path| "[lsp]\nstart = \"manual\"\n".to_owned();
    let mut flow = Flow::with_config("run-tests-cmake-builds", true, manual);
    let asked = flow.asked.display().to_string();
    let script = format!("#!/bin/sh\necho \"${{PWD##*/}}: $*\" >> '{asked}'\n");
    let cmake = flow.scratch.write("bin/cmake", script.as_bytes());
    set_mode(&cmake, 0o755);
    flow.scratch.write("shop/CMakeLists.txt", b"");
    let minutes = |n: u64| Duration::from_secs(60 * n);
    set_up(&flow, "build", ".", minutes(9));
    set_up(&flow, "out/build/asan", ".", minutes(6));
    set_up(&flow, PICKED, ".", minutes(3));
    set_up(&flow, "copied", "../elsewhere", minutes(1));
    flow.visit("shop/t/sums.c", FILE);

    // `build` first, then the one that was set up last.
    lists(&mut flow, "C-c c a", &["build", PICKED, "out/build/asan"]);
    assert!(!flow.asked.exists(), "the list ran one");
    flow.app.send_keys("C-n RET");
    ran(&mut flow, &[PICKED]);
    flow.app.send_keys("C-c c a");
    ran(&mut flow, &[PICKED; 2]);

    // The list again: the picked one goes first, and leaving the list changes nothing.
    let picked_first = [PICKED, "build", "out/build/asan"];
    lists(&mut flow, "C-u C-c c a", &picked_first);
    flow.app.send_keys("C-g");
    flow.app.wait_for("no prompt", |state| !asks(state));

    // The last command and the pick are handed over each by itself.
    let (_old, mut flow) = restarted(flow, "sums.c");
    flow.app.send_keys("C-c c r");
    ran(&mut flow, &[PICKED; 3]);
    flow.app.send_keys("C-c c a");
    ran(&mut flow, &[PICKED; 4]);

    std::fs::remove_dir_all(flow.scratch.path().join("shop").join(PICKED)).unwrap();
    lists(&mut flow, "C-c c a", &["build", "out/build/asan"]);
    flow.app.send_keys("RET");
    ran(&mut flow, &[PICKED, PICKED, PICKED, PICKED, "build"]);
}
