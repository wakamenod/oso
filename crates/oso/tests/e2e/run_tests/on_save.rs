//! Running a project's last tests again at each save, in the running app (ADR 0361, step 9c).
//!
//! Must not depend on: a `cargo` installed; the script of the flows beside this stands in for it.

use std::time::Duration;

use serde_json::json;

use super::super::agent::let_in;
use super::Flow;

const FILE: &str = "cargo test --lib";
const RUN: &str = "test --lib";
const WORD: &str = "tests on save";

fn on(flow: &mut Flow) {
    flow.app.send_keys("C-c c s");
    flow.app.wait_for("the header's word", |state| {
        (state["modeline"].as_str()).is_some_and(|line| line.contains(WORD))
    });
}

/// Waits until the tests ran `times` times in all, and the last run ended.
fn ran(flow: &mut Flow, times: usize) {
    flow.ran(&vec![RUN; times]);
    flow.app.wait_for("the run's end", |state| {
        !(state["modeline"].as_str()).is_some_and(|line| line.contains("run 0:"))
    });
}

/// An agent's save waits in its buffer, and the person's next one there runs the tests, with no edit.
fn an_agent_s_save_waits(flow: &mut Flow) {
    let mut agent = let_in(&mut flow.app);
    let text = json!({ "name": "insert", "arg": "// a\n", "reach": "change" });
    agent.call("run", Some(text)).unwrap();
    let saved = agent.run("save-buffer", None, "change").unwrap();
    assert_eq!(
        saved["waits"], "tests waits for the person in lib.rs",
        "{saved}"
    );
    // A run of it would show by now; the person's save, right after, would stop it before it did.
    std::thread::sleep(Duration::from_millis(1500));
    flow.ran(&[RUN; 2]);
    flow.app.send_keys("C-x C-s");
    ran(flow, 3);
    // The run's end hides the header until the next key.
    flow.app.send_keys("C-f");
    flow.app.wait_for("nothing that waits", |state| {
        (state["modeline"].as_str()).is_some_and(|line| !line.contains("waits"))
    });
}

#[test]
#[ignore = "opens a window"]
fn a_save_of_the_person_s_runs_the_last_tests_again_and_an_agent_s_does_not() {
    // With no language server, the tests alone wait after an agent's save.
    let config = |_: &std::path::Path| "[lsp]\nstart = \"manual\"\n".to_owned();
    let mut flow = Flow::with_config("run-on-save", true, config);
    // Nothing ran yet, so there is nothing to run again.
    flow.says_to("C-c c s", "No tests ran in this project yet");
    flow.shows("C-c c f", FILE);
    flow.app.send_keys("RET");
    ran(&mut flow, 1);
    // Off, a save runs nothing: the next count would tell.
    flow.app.send_keys("SPC C-x C-s");
    flow.app
        .wait_for("the save", |state| state["buffer"]["modified"] == false);
    on(&mut flow);
    flow.app.send_keys("SPC C-x C-s");
    ran(&mut flow, 2);

    an_agent_s_save_waits(&mut flow);

    // Two unsaved files: the save of one runs nothing and says why, and that of the other runs the tests.
    flow.visit("shop/src/b.rs", "fn b() {}\n");
    flow.app.send_keys("SPC C-x b l i b . r s RET SPC");
    flow.app.send_keys("C-x C-s");
    flow.app.wait_for("why nothing ran", |state| {
        (state["echo"].as_str()).is_some_and(|echo| echo == "Tests not run: src/b.rs is not saved")
    });
    flow.app.send_keys("C-x b b . r s RET C-x C-s");
    ran(&mut flow, 4);

    // A save during a run stops it, and one more starts.
    flow.scratch.write("early", b"");
    flow.app.send_keys("SPC C-x C-s");
    flow.ran(&[RUN; 5]);
    flow.app.send_keys("SPC C-x C-s");
    flow.ran(&[RUN; 6]);
    std::fs::remove_file(flow.scratch.path().join("early")).unwrap();
    flow.scratch.write("go", b"");
    ran(&mut flow, 6);

    // Off again.
    flow.app.send_keys("C-c c s");
    flow.app.wait_for("no word", |state| {
        (state["modeline"].as_str()).is_some_and(|line| !line.contains(WORD))
    });
    flow.app.send_keys("SPC C-x C-s");
    flow.app
        .wait_for("the save", |state| state["buffer"]["modified"] == false);
    flow.app.send_keys("C-c c r");
    ran(&mut flow, 7);
    // Had that save run them too, there were one more by now.
    flow.ran(&[RUN; 7]);
}
