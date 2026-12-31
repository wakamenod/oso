//! Going to an error while the tests still run, in the running app (ADR 0361, step 4e): the failures take the output's place at
//! the end, unless the person moved in it.
//!
//! Must not depend on: a `cargo` installed. A script stands in for it, and ends when it is told to.

use std::time::{Duration, Instant};

use super::super::config::set_mode;
use super::{Flow, TESTS, code_row, windows};

const RUN: &str = "*run: shop*";

/// What cargo writes for two tests that failed, before the line that ends it.
const FAILURES: &str = "running 2 tests\n\nfailures:\n\n\
    ---- adds stdout ----\n\nthread 'adds' (1) panicked at src/lib.rs:5:5:\nno\n\n\
    ---- sums stdout ----\n\nthread 'sums' (1) panicked at src/lib.rs:10:5:\nno\n\n\
    failures:\n    adds\n    sums\n\n";
const END: &str =
    "test result: FAILED. 0 passed; 2 failed; 0 ignored; 0 measured; 0 filtered out\n";

/// Goes to the second error, once the output has both.
fn goes_to_the_second_error(flow: &mut Flow) {
    let started = Instant::now();
    loop {
        flow.app.send_keys("C-x `");
        std::thread::sleep(Duration::from_millis(100));
        if code_row(&flow.app.state()) == Some(9) {
            return;
        }
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "no second error"
        );
    }
}

/// Lets the stand-in end, and waits until oso took that in: its words hide the header until the next key.
fn ends(flow: &mut Flow) {
    flow.scratch.write("go", b"");
    flow.app
        .wait_for("the run's end", |state| state["modeline"].is_null());
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_failures_come_after_a_jump_but_not_over_what_the_person_reads() {
    let mut flow = Flow::new("run-tests-jumped", true);
    let at = flow.scratch.path().display().to_string();
    flow.scratch.write("failures", FAILURES.as_bytes());
    flow.scratch.write("end", END.as_bytes());
    let script = format!(
        "#!/bin/sh\necho \"$*\" >> '{at}/asked'\ncat '{at}/failures'\n\
         while ! [ -e '{at}/go' ]; do sleep 0.1; done\nrm '{at}/go'\ncat '{at}/end'\nexit 101\n"
    );
    let cargo = flow.scratch.write("bin/cargo", script.as_bytes());
    set_mode(&cargo, 0o755);
    flow.shows("C-c c f", "cargo test --lib");
    flow.app.send_keys("RET");
    flow.ran(&["test --lib"]);
    flow.app
        .wait_for("the run's window", |state| windows(state) == 2);

    // oso alone moved in the output: the failures come, at the one that was gone to.
    goes_to_the_second_error(&mut flow);
    ends(&mut flow);
    flow.app.send_keys("C-x o");
    flow.at("the second failure", TESTS, 6);
    flow.app.send_keys("C-x o");

    // The person moved there too: the output stays, and `o` brings the failures.
    flow.app.send_keys("C-c c r");
    flow.ran(&["test --lib", "test --lib"]);
    goes_to_the_second_error(&mut flow);
    flow.app.send_keys("C-x o C-p C-x o");
    ends(&mut flow);
    flow.app.send_keys("C-x o");
    flow.app
        .wait_for("the output", |state| state["buffer"]["name"] == RUN);
    flow.app.send_keys("o");
    flow.app
        .wait_for("the failures", |state| state["buffer"]["name"] == TESTS);
}
