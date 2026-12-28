//! Running the tests of a file, in the running app (ADR 0361, step 4d): the command shown the first
//! time, the test at the cursor, the last one again, and going to a failure.
//!
//! Must not depend on: a `cargo` installed. A script that a dev build takes from `OSO_DEV_CARGO` stands
//! in for it, as no test may set the app's `PATH`.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::config::set_mode;
use super::harness::{App, Scratch};
use super::starts::{project, record_line};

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
        let config = scratch.write("conf/config.toml", b"");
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
        let set = [("OSO_DEV_CARGO", cargo.as_os_str())];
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

    // `RET` goes there, and `M-,` back to the code as it was before it followed.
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
    flow.app.send_keys("M-,");
    flow.at("the code as it was", "lib.rs", 1);

    std::fs::remove_file(flow.scratch.path().join("fail")).unwrap();
    flow.app.send_keys("C-c c f");
    flow.ran(&["test --lib", "test --lib"]);
    flow.app.send_keys("C-x o");
    flow.at("the tests that passed", TESTS, 0);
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
