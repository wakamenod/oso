//! Running the tests of a file, in the running app (ADR 0361, step 4d): the command shown the first
//! time, the test at the cursor, the last one again, and going to a failure.
//!
//! Must not depend on: a `cargo` installed. A script that a dev build takes from `OSO_DEV_CARGO` stands
//! in for it, as no test may set the app's `PATH`.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::config::set_mode;
use super::harness::{App, Scratch};
use super::starts::{project, record_line};

mod cmake;
mod gradle;
mod haskell;
mod jumped;
mod maven;
mod ocaml;
mod on_save;
mod own;
mod restart;
mod swift;
mod xcode;

const FILE: &str = "fn code() {}\n\n#[test]\nfn adds() {\n    code();\n}\n\n#[test]\nfn sums() {\n    code();\n}\n";

/// What cargo writes for a test that failed, at the last test's line.
const FAILED: &str = "running 1 test\ntest sums ... FAILED\n\nfailures:\n\n---- sums stdout ----\n\n\
    thread 'sums' (1) panicked at src/lib.rs:10:5:\nno\n\nfailures:\n    sums\n\n\
    test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 1 filtered out\n";

fn asks(state: &Value) -> bool {
    (state["prompts"].as_array()).is_some_and(|all| !all.is_empty())
}

const TESTS: &str = "*tests: shop*";

fn windows(state: &Value) -> usize {
    state["windows"].as_array().map_or(0, Vec::len)
}

/// The line that the window of the code is on.
fn code_row(state: &Value) -> Option<u64> {
    let mut buffers = state["buffers"].as_array()?.iter();
    let id = &buffers.find(|buffer| buffer["name"] == "lib.rs")?["id"];
    let mut windows = state["windows"].as_array()?.iter();
    let code = windows.find(|window| window["buffer"] == *id)?;
    code["selections"][0]["row"].as_u64()
}

struct Flow {
    scratch: Scratch,
    asked: PathBuf,
    app: App,
}

impl Flow {
    /// The app visiting `src/lib.rs` of a project with two tests, which is trusted if `trusted`.
    fn new(name: &str, trusted: bool) -> Self {
        Self::with_config(name, trusted, |_| String::new())
    }

    /// The same, with the configuration that `config` makes for the scratch directory.
    fn with_config(name: &str, trusted: bool, config: impl Fn(&Path) -> String) -> Self {
        let scratch = Scratch::new(name);
        set_mode(scratch.path(), 0o700);
        let root = project(&scratch, "shop", &["lib.rs"]);
        scratch.write("shop/Cargo.toml", b"[package]\nname = \"shop\"\n");
        let file = scratch.write("shop/src/lib.rs", FILE.as_bytes());
        let line = if trusted {
            record_line(&root)
        } else {
            String::new()
        };
        let record = scratch.write("conf/trusted-projects", line.as_bytes());
        set_mode(&record, 0o600);
        // No language server of the Mac's own starts, whatever the flow is about.
        let config = config(scratch.path());
        let config = match config.contains("[lsp]") {
            true => config,
            false => format!("{config}\n[lsp]\nstart = \"manual\"\n"),
        };
        let config = scratch.write("conf/config.toml", config.as_bytes());
        set_mode(&config, 0o600);
        scratch.write("failed", FAILED.as_bytes());
        let asked = scratch.path().join("asked");
        let at = scratch.path().display();
        let script = format!(
            "#!/bin/sh\necho \"$*\" >> '{at}/asked'\nif [ -e '{at}/early' ]; then\n\
             while ! [ -e '{at}/go' ]; do sleep 0.1; done\necho 'running 1 test'; exit 0; fi\n\
             [ -e '{at}/fail' ] && cat '{at}/failed' && exit 101\n\
             echo 'test result: ok. 1 passed; 0 failed; 0 ignored'\n"
        );
        let cargo = scratch.write("bin/cargo", script.as_bytes());
        set_mode(&cargo, 0o755);
        // The flow with Node's tests writes it.
        let node = scratch.path().join("bin/node");
        // The flow with Swift's tests writes it.
        let swift = scratch.path().join("bin/swift");
        // The flow with CMake's tests writes it.
        let cmake = scratch.path().join("bin/cmake");
        // The flow with Haskell's tests writes it.
        let cabal = scratch.path().join("bin/cabal");
        let fvm = scratch.path().join("fvm");
        let set = [
            ("OSO_DEV_CARGO", cargo.as_os_str()),
            ("OSO_DEV_NODE", node.as_os_str()),
            ("OSO_DEV_SWIFT", swift.as_os_str()),
            ("OSO_DEV_CMAKE", cmake.as_os_str()),
            ("OSO_DEV_CABAL", cabal.as_os_str()),
            // The flow with Dart's tests makes it.
            ("FVM_CACHE_PATH", fvm.as_os_str()),
            // Only `[run] env` hands it on.
            ("OSO_FLOW_VALUE", "handed".as_ref()),
        ];
        let mut app = App::start_with_file_config_and_env(&file, scratch.path(), &config, &set);
        app.wait_until_ready();
        app.wait_for("the file's project", |state| {
            let project = (state["modeline"].as_str()).is_some_and(|line| line.contains("shop"));
            project && state["buffer"]["secret"] == false
        });
        Self {
            scratch,
            asked,
            app,
        }
    }

    /// Writes `text` to the file `path`, and visits it.
    fn visit(&mut self, path: &str, text: &str) {
        let file = self.scratch.write(path, text.as_bytes());
        let keys: Vec<String> = (file.to_str().unwrap().chars()).map(String::from).collect();
        self.app
            .send_keys(&format!("C-x C-f C-a C-k {} RET", keys.join(" ")));
        let name = file.file_name().unwrap().to_str().unwrap().to_owned();
        self.app.wait_for("the file and its project", |state| {
            let project = (state["modeline"].as_str()).is_some_and(|line| line.contains("shop"));
            state["buffer"]["name"] == *name && project
        });
    }

    /// Sends `keys` until oso says `words`: the tests of a file are found on a thread, and a language
    /// server may say something of its own.
    fn says_to(&mut self, keys: &str, words: &str) {
        let started = Instant::now();
        loop {
            self.app.send_keys(keys);
            let state = self.app.wait_for("words", |state| {
                state["echo"].as_str().is_some_and(|echo| !echo.is_empty())
            });
            if state["echo"].to_string().contains(words) {
                return;
            }
            assert!(started.elapsed() < Duration::from_secs(20), "{state}");
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Waits until the cursor is on `row` of the buffer `name`.
    fn at(&mut self, what: &str, name: &str, row: u64) {
        self.app.wait_for(what, |state| {
            state["buffer"]["name"] == name && state["cursor"]["row"] == row
        });
    }

    /// Waits until the stand-in was asked for `runs`, a line of words for each.
    fn ran(&self, runs: &[&str]) {
        let started = Instant::now();
        let read = || std::fs::read_to_string(&self.asked).unwrap_or_default();
        let read = || read().lines().map(str::to_owned).collect::<Vec<_>>();
        while read() != runs {
            let late = started.elapsed() > Duration::from_secs(20);
            assert!(!late, "{:?}, not {runs:?}", read());
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Waits in the other window until it shows the tests that failed, and comes back. The output's window is there
    /// before the run ends, and it keeps the output if a key moves its cursor by then.
    fn shows_failures(&mut self) {
        self.app
            .wait_for("the run's window", |state| windows(state) == 2);
        self.app.send_keys("C-x o");
        self.app.wait_for("the failures' window", |state| {
            state["buffer"]["name"] == TESTS
        });
        self.app.send_keys("C-x o");
    }

    /// Asks for a test with `keys` until its command shows: the tests of a file are found on a thread.
    fn shows(&mut self, keys: &str, row: &str) {
        let started = Instant::now();
        loop {
            self.app.send_keys(keys);
            let state = self
                .app
                .wait_for("a prompt, or why there is none", |state| {
                    asks(state) || state["echo"].as_str().is_some_and(|echo| !echo.is_empty())
                });
            if asks(&state) {
                break;
            }
            let late = started.elapsed() > Duration::from_secs(20);
            assert!(
                !late && state["echo"].to_string().contains("not known yet"),
                "{state}"
            );
        }
        self.app.wait_for("the command alone", |state| {
            let rows = &state["prompts"][0]["completion"]["rows"];
            rows.as_array().is_some_and(|rows| rows[..] == [row])
        });
    }
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_test_at_the_cursor_shows_its_command_once_and_then_runs() {
    let mut flow = Flow::new("run-tests", true);
    let (adds, sums) = ("test --lib -- adds --exact", "test --lib -- sums --exact");
    flow.app.send_keys("C-n C-n C-n");
    flow.shows("C-c c t", &format!("cargo {adds}"));
    flow.app.send_keys("C-g");
    flow.app.wait_for("no prompt", |state| !asks(state));
    assert!(!flow.asked.exists(), "C-g ran it");
    flow.shows("C-c c t", &format!("cargo {adds}"));
    flow.app.send_keys("RET");
    flow.ran(&[adds]);
    // Else oso asks whether to stop it.
    flow.app
        .wait_for("the end", |state| state["modeline"].is_null());

    // From then on it runs at once. The cursor is below the last test.
    flow.scratch.write("fail", b"");
    flow.app.send_keys("M-> C-c c t");
    flow.ran(&[adds, sums]);
    // The line that tells the end is withheld, and the state has no modeline beside it.
    flow.app
        .wait_for("the end", |state| state["modeline"].is_null());
    // No test is at the cursor or above it: the last one runs again.
    flow.app.send_keys("M-< C-c c t");
    flow.ran(&[adds, sums, sums]);
    flow.app
        .wait_for("the end", |state| state["modeline"].is_null());
    flow.app.send_keys("C-x `");
    flow.app.wait_for("the failure's line", |state| {
        state["buffer"]["name"] == "lib.rs" && state["cursor"]["row"] == 9
    });
    flow.app.send_keys("C-c c f");
    flow.ran(&[adds, sums, sums, "test --lib"]);
    flow.shows("C-u C-c c a", "cargo test --workspace --no-fail-fast");
    flow.app.send_keys("C-g");
}

/// `cargo` ends with 0 where a test called `exit(0)`, and tells no result of the program.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_test_program_that_ended_early_is_no_pass_though_cargo_ends_well() {
    let mut flow = Flow::new("run-tests-early", true);
    flow.scratch.write("early", b"");
    flow.shows("C-c c a", "cargo test --workspace --no-fail-fast");
    flow.app.send_keys("RET");
    flow.ran(&["test --workspace --no-fail-fast"]);
    flow.app.send_keys("C-x 1");
    flow.app.wait_for("the run in the header", |state| {
        state["modeline"].to_string().contains("run 0:")
    });
    flow.scratch.write("go", b"");
    // The line that tells the end is withheld, and the state has no modeline beside it.
    (flow.app).wait_for("the end", |state| state["modeline"].is_null());
    flow.app.send_keys("C-n");
    flow.app
        .wait_for("the failures' window", |state| windows(state) == 2);
    flow.app.send_keys("C-x o");
    flow.at("the program that ended early", TESTS, 3);
}

/// Two tests that failed: the code beside follows a move between them, `o` turns to the output and
/// back, and `q` puts the code where it was. Mended, the window says so.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_failures_take_the_output_s_place_and_the_code_follows_them() {
    let mut flow = Flow::new("run-tests-view", true);
    flow.scratch.write("fail", b"");
    let two = FAILED.replace(
        "---- sums stdout ----",
        "---- adds stdout ----\n\nthread 'adds' (1) panicked at src/lib.rs:5:5:\nno\n\n\
         ---- sums stdout ----",
    );
    flow.scratch.write("failed", two.as_bytes());
    flow.app.send_keys("C-n");
    flow.shows("C-c c f", "cargo test --lib");
    flow.app.send_keys("RET");
    flow.app
        .wait_for("the run's window", |state| windows(state) == 2);
    flow.app.send_keys("C-x o");
    flow.at("the first failure", TESTS, 3);
    flow.app.send_keys("n");
    flow.at("the second failure", TESTS, 6);
    let follows = |flow: &mut Flow, row| {
        flow.app.wait_for("the code beside", |state| {
            state["buffer"]["name"] == TESTS && code_row(state) == Some(row)
        });
    };
    follows(&mut flow, 9);
    flow.app.send_keys("o");
    flow.app.wait_for("the output at that test", |state| {
        state["buffer"]["name"] == "*run: shop*" && state["cursor"]["row"].as_u64() > Some(6)
    });
    flow.app.send_keys("o");
    flow.at("the same failure", TESTS, 6);
    flow.app.send_keys("p");
    follows(&mut flow, 4);
    flow.app.send_keys("q");
    flow.at("the code as it was", "lib.rs", 1);
    flow.app.wait_for("one window", |state| windows(state) == 1);

    // `RET` goes there, and `lsp-go-back` to the code as it was before it followed.
    flow.app.send_keys("C-c c v");
    flow.app
        .wait_for("the failures again", |state| windows(state) == 2);
    flow.app.send_keys("C-x o");
    flow.at("the first failure", TESTS, 3);
    // By itself: the move is seen once the keys sent together are done.
    flow.app.send_keys("n");
    follows(&mut flow, 9);
    flow.app.send_keys("RET");
    flow.at("the failure's line", "lib.rs", 9);
    // By its name: `M-,` runs it only where a language server follows the file.
    flow.app.run_command("lsp-go-back", None).unwrap();
    flow.at("the code as it was", "lib.rs", 1);

    std::fs::remove_file(flow.scratch.path().join("fail")).unwrap();
    flow.app.send_keys("C-c c f");
    flow.ran(&["test --lib", "test --lib"]);
    flow.app.send_keys("C-x o");
    flow.at("the tests that passed", TESTS, 0);
    // From here all of the project's run too, though the window has no file.
    flow.app.send_keys("C-c c a");
    let all = "test --workspace --no-fail-fast";
    flow.ran(&["test --lib", "test --lib", all]);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn no_test_runs_in_a_project_that_is_not_trusted() {
    let mut flow = Flow::new("run-tests-no", false);
    for keys in ["C-c c t", "C-c c f", "C-c c a", "C-u C-c c a"] {
        flow.app.send_keys(keys);
        flow.app.wait_for("why nothing ran", |state| {
            (state["echo"].as_str())
                .is_some_and(|echo| echo.contains("this project is not trusted"))
        });
        flow.app.send_keys("C-n");
        flow.app.wait_for("it gone", |state| {
            state["echo"].as_str().is_none_or(str::is_empty)
        });
    }
    assert!(!flow.asked.exists());
}

/// Node names a test's file from the run's directory and its calls by whole paths: the failure is said
/// by the first, and `RET` goes to the second.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_failure_of_node_s_runner_is_gone_to_where_it_failed() {
    let mut flow = Flow::new("run-tests-node", true);
    let at = flow.scratch.path().display().to_string();
    let failed = format!(
        "\u{25b6} sums\n  \u{2716} adds (1ms)\n\u{2716} sums (2ms)\n\u{2139} tests 1\n\u{2139} pass 0\n\u{2139} fail 1\n\n\
         \u{2716} failing tests:\n\ntest at [id]/a.test.js:2:3\n\u{2716} adds (1ms)\n  \
         AssertionError [ERR_ASSERTION]: 1 == 2\n      \
         at TestContext.<anonymous> ({at}/shop/js/[id]/a.test.js:3:12)\n      \
         at Test.run (node:internal/test_runner/test:1382:25)\n"
    );
    flow.scratch.write("failed", failed.as_bytes());
    let script = format!("#!/bin/sh\necho \"$*\" >> '{at}/asked'\ncat '{at}/failed'\nexit 1\n");
    let node = flow.scratch.write("bin/node", script.as_bytes());
    set_mode(&node, 0o755);
    (flow.scratch).write(
        "shop/js/package.json",
        br#"{"scripts": {"test": "node --test"}}"#,
    );
    flow.visit(
        "shop/js/[id]/a.test.js",
        "describe(\"sums\", () => {\n  it(\"adds\", () => {\n    assert.equal(1, 2);\n  });\n});\n",
    );
    let words = "node --test '--test-reporter=spec' '[[]id[]]/a.test.js'";
    flow.shows("C-c c f", &format!("cd js && {words}"));
    flow.app.send_keys("RET");
    flow.ran(&["--test --test-reporter=spec [[]id[]]/a.test.js"]);
    flow.app
        .wait_for("the run's window", |state| windows(state) == 2);
    flow.app.send_keys("C-x o");
    flow.at("the failure", TESTS, 3);
    flow.app.send_keys("RET");
    flow.at("the line that failed", "a.test.js", 2);
}

/// The project's own vitest and jest run by the path that the prompt shows, and `RET` goes to the line that
/// failed; once others can change one, oso says why and nothing runs.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_project_s_own_vitest_and_jest_run_its_tests() {
    let mut flow = Flow::new("run-tests-packages", true);
    let at = flow.scratch.path().display().to_string();
    let failed = " \u{276f} [id]/a.test.tsx (1 test | 1 failed) 3ms\n\n FAIL  [id]/a.test.tsx > sums > adds\n\
         AssertionError: expected 1 to be 2\n\n \u{276f} [id]/a.test.tsx:3:15\n\n\
         \u{23af}\u{23af}\u{23af}\u{23af}[1/1]\u{23af}\n\n Test Files  1 failed | 1 passed (2)\n      Tests  1 failed | 1 passed (2)\n";
    let passed = "PASS [id]/a.test.tsx\n\nTests:       4 skipped, 1 passed, 5 total\n";
    let bin = "shop/node_modules/.bin";
    let mut programs = Vec::new();
    for (name, output, code) in [("vitest", failed, 1), ("jest", passed, 0)] {
        flow.scratch
            .write(&format!("{name}-output"), output.as_bytes());
        let script = format!(
            "#!/bin/sh\necho \"{name} $*\" >> '{at}/asked'\ncat '{at}/{name}-output'\nexit {code}\n"
        );
        let program = (flow.scratch).write(&format!("{bin}/{name}"), script.as_bytes());
        set_mode(&program, 0o755);
        programs.push(program);
    }
    for path in ["shop", "shop/node_modules", bin] {
        set_mode(&flow.scratch.path().join(path), 0o755);
    }
    let package = |name: &str| format!("{{\"scripts\": {{\"test\": \"{name}\"}}}}");
    (flow.scratch).write("shop/js/package.json", package("vitest").as_bytes());
    flow.visit(
        "shop/js/[id]/a.test.tsx",
        "describe(\"sums\", () => {\n  it(\"adds\", () => {\n    expect(1).toBe(2);\n  });\n});\n",
    );
    let words = "run '--reporter=default' '[id]/a.test.tsx'";
    flow.shows(
        "C-c c f",
        &format!("cd js && ../node_modules/.bin/vitest {words}"),
    );
    flow.app.send_keys("RET");
    let vitest = "vitest run --reporter=default [id]/a.test.tsx";
    flow.ran(&[vitest]);
    flow.app
        .wait_for("the run's window", |state| windows(state) == 2);
    flow.app.send_keys("C-x o");
    flow.at("the failure", TESTS, 3);
    flow.app.send_keys("RET");
    flow.at("the line that failed", "a.test.tsx", 2);

    // jest is another program, so its command is shown too.
    (flow.scratch).write("shop/js/package.json", package("jest").as_bytes());
    let words = "--runTestsByPath '[id]/a.test.tsx' -t '^sums adds$'";
    flow.shows(
        "C-c c t",
        &format!("cd js && ../node_modules/.bin/jest {words}"),
    );
    flow.app.send_keys("RET");
    let jest = "jest --runTestsByPath [id]/a.test.tsx -t ^sums adds$";
    flow.ran(&[vitest, jest]);

    set_mode(&programs[1], 0o775);
    flow.says_to("C-c c t", "others can change it");
    flow.ran(&[vitest, jest]);
}

/// The `dart` of the SDK that the project's link leads to runs the tests of a plain package, by the path that
/// the prompt shows; a failure in its events is gone to. Those of a device run nothing, and a
/// Flutter package's run by the SDK's `flutter`.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_sdk_s_dart_runs_a_plain_package_s_tests() {
    let mut flow = Flow::new("run-tests-dart", true);
    let at = flow.scratch.path().display().to_string();
    let test =
        r#"{"id":2,"name":"outer adds","suiteID":0,"line":3,"column":5,"url":"package:a/a.dart"}"#;
    let trace = r"package:matcher  expect\ntest/a_test.dart 4:7  main.<fn>.<fn>\n";
    let failed = format!(
        "Resolving dependencies...\n{{\"protocolVersion\":\"0.1.1\",\"type\":\"start\"}}\n\
         {{\"suite\":{{\"id\":0,\"path\":\"test/a_test.dart\"}},\"type\":\"suite\"}}\n\
         {{\"test\":{test},\"type\":\"testStart\"}}\n\
         {{\"testID\":2,\"error\":\"Expected: <2>\",\"stackTrace\":\"{trace}\",\"type\":\"error\"}}\n\
         {{\"testID\":2,\"result\":\"failure\",\"hidden\":false,\"type\":\"testDone\"}}\n\
         {{\"success\":false,\"type\":\"done\"}}\n"
    );
    flow.scratch.write("failed", failed.as_bytes());
    // Dart's server is of this program too: it stays, and says nothing.
    let script = format!(
        "#!/bin/sh\n[ \"$1\" = test ] || [ \"$3\" = test ] || exec cat > /dev/null\necho \"$*\" >> '{at}/asked'\n\
         cat '{at}/failed'\nexit 1\n"
    );
    let sdk = "fvm/versions/9.9.9";
    let dart = (flow.scratch).write(
        &format!("{sdk}/bin/cache/dart-sdk/bin/dart"),
        script.as_bytes(),
    );
    set_mode(&dart, 0o755);
    let link = flow.scratch.path().join("shop/.fvm");
    std::fs::create_dir(&link).expect("the link's directory");
    std::os::unix::fs::symlink(flow.scratch.path().join(sdk), link.join("flutter_sdk"))
        .expect("the link");
    (flow.scratch).write("shop/app/pubspec.yaml", b"name: app\n");
    let text = "void main() {\n  group('outer', () {\n    test('adds', () {\n      expect(1, 2);\n    });\n  });\n}\n";
    flow.visit("shop/app/test/a_test.dart", text);
    flow.app.send_keys("C-n C-n C-n");
    let dart = dart.canonicalize().expect("the stand-in");
    let words = "test '--reporter=json' '--name=^outer adds$' test/a_test.dart";
    flow.shows("C-c c t", &format!("cd app && {} {words}", dart.display()));
    flow.app.send_keys("RET");
    let ran = "test --reporter=json --name=^outer adds$ test/a_test.dart";
    flow.ran(&[ran]);
    flow.app
        .wait_for("the run's window", |state| windows(state) == 2);
    flow.app.send_keys("C-x o");
    flow.at("the failure", TESTS, 3);
    flow.app.send_keys("RET");
    flow.at("the line that failed", "a_test.dart", 3);

    flow.visit("shop/app/integration_test/b_test.dart", text);
    flow.says_to("C-c c f", "run on a device; C-c c c");
    (flow.scratch).write(
        "shop/app/pubspec.yaml",
        b"dependencies:\n  flutter:\n    sdk: flutter\n",
    );
    // The program is another, so its command is shown first.
    let flutter = (flow.scratch).write(&format!("{sdk}/bin/flutter"), script.as_bytes());
    set_mode(&flutter, 0o755);
    flow.visit("shop/app/test/c_test.dart", text);
    let flutter = flutter.canonicalize().expect("the stand-in");
    let words = "--suppress-analytics --no-version-check test --machine test/c_test.dart";
    flow.shows(
        "C-c c f",
        &format!("cd app && {} {words}", flutter.display()),
    );
    flow.app.send_keys("RET");
    flow.ran(&[ran, words]);
}

const PYTHON: &str = "import unittest\n\nclass Adds(unittest.TestCase):\n    def test_a(self):\n        self.fail()\n";

/// A project's own Python runs its tests, by the path that the prompt shows; once it fails a check,
/// oso says why and no other runs in its place.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_project_s_own_python_runs_its_tests_until_it_fails_a_check() {
    let mut flow = Flow::new("run-tests-python", true);
    let at = flow.scratch.path().display().to_string();
    flow.scratch.write("shop/.venv/pyvenv.cfg", b"");
    let rule = "=".repeat(70);
    let line = "-".repeat(70);
    let failed = format!(
        "test_a (t.test_a.Adds.test_a) ... FAIL\n\n{rule}\nFAIL: test_a (t.test_a.Adds.test_a)\n{line}\n\
         Traceback (most recent call last):\n  File \"{at}/shop/t/test_a.py\", line 5, in test_a\n    \
         self.fail()\nAssertionError: None\n\n{line}\nRan 1 test in 0.000s\n\nFAILED (failures=1)\n"
    );
    flow.scratch.write("failed", failed.as_bytes());
    // The trap first: once `asked` is there, the test may end the run.
    let script = format!(
        "#!/bin/sh\ntrap \"echo >> '{at}/stopped'; exit 1\" TERM\n\
         echo \"$*\" >> '{at}/asked'\n\
         while [ -e '{at}/hold' ]; do sleep 0.1; done\ncat '{at}/failed'\nexit 1\n"
    );
    let python = (flow.scratch).write("shop/.venv/bin/python", script.as_bytes());
    for path in [
        "shop",
        "shop/.venv",
        "shop/.venv/bin",
        "shop/.venv/bin/python",
    ] {
        set_mode(&flow.scratch.path().join(path), 0o755);
    }
    set_mode(&flow.scratch.path().join("shop/.venv/pyvenv.cfg"), 0o644);
    flow.visit("shop/t/test_a.py", PYTHON);
    let words = "-m unittest -v t.test_a.Adds.test_a";
    flow.app.send_keys("M->");
    flow.shows("C-c c t", &format!(".venv/bin/python {words}"));
    flow.app.send_keys("RET");
    flow.ran(&[words]);
    flow.app
        .wait_for("the run's window", |state| windows(state) == 2);
    flow.app.send_keys("C-x o");
    flow.at("the failure", TESTS, 3);
    flow.app.send_keys("RET");
    flow.at("the test's own line", "test_a.py", 4);

    set_mode(&python, 0o777);
    flow.says_to("C-c c t", "others can change it");
    // Node's: only where the test script is its runner, and the file's name is no pattern.
    let package = |script: &str| format!("{{\"scripts\": {{\"test\": \"{script}\"}}}}");
    (flow.scratch).write(
        "shop/js/package.json",
        package("vitest run --coverage").as_bytes(),
    );
    flow.visit("shop/js/[id]/a.test.js", "it(\"adds (1)\", () => {});\n");
    flow.says_to("C-c c t", "oso does not know this test script");
    (flow.scratch).write("shop/js/package.json", package("node --test").as_bytes());
    let node = r"node --test '--test-reporter=spec' '--test-name-pattern=^adds \(1\)$' '[[]id[]]/a.test.js'";
    flow.shows("C-u C-c c t", &format!("cd js && {node}"));
    flow.app.send_keys("C-g");
    // A test whose name only running tells is not run, nor the one above it.
    flow.visit(
        "shop/a_spec.rb",
        "describe(\"a\") {\n  it(\"b\") { }\n  it(\"each #{n}\") { }\n}\n",
    );
    flow.app.send_keys("C-n C-n");
    flow.says_to("C-c c t", "This test's name is made as it runs");
    flow.ran(&[words]);

    // Taking back the project's trust ends the run that goes on.
    set_mode(&python, 0o755);
    flow.scratch.write("hold", b"");
    flow.visit("shop/t/test_a.py", PYTHON);
    flow.app.send_keys("M-> C-c c t");
    flow.ran(&[words, words]);
    let record = flow.scratch.write("conf/trusted-projects", b"");
    set_mode(&record, 0o600);
    let started = Instant::now();
    while !flow.scratch.path().join("stopped").exists() {
        assert!(started.elapsed() < Duration::from_secs(20), "it runs still");
        std::thread::sleep(Duration::from_millis(50));
    }
}
