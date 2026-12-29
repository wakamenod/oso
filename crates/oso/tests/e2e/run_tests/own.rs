//! The person's own commands of `[run]`, in the running app (ADR 0361, step 8).
//!
//! Must not depend on: a tool installed; the stand-in for `cargo` is what runs.

use super::Flow;

/// The person's own commands of `[run]` take the place of oso's, show once as they are written there, and
/// a run gets the variables that `env` names.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_person_s_own_commands_run_in_place_of_oso_s() {
    let mut flow = Flow::with_config("run-tests-own", true, |at| {
        let at = at.display();
        format!(
            "[run]\nenv = [\"OSO_FLOW_VALUE\"]\n\n\
             [run.tests.rust]\nat-point = [\"cargo\", \"own\", \"{{file}}\", \"--only={{test}}\"]\n\
             reads = \"cargo\"\n\n\
             [run.projects.\"{at}/shop\"]\n\
             compile = \"echo compile $OSO_FLOW_VALUE >> {at}/asked\"\n"
        )
    });
    let adds = "own src/lib.rs --only=adds";
    flow.app.send_keys("C-n C-n C-n");
    flow.shows("C-c c t", "cargo own src/lib.rs '--only=adds'");
    flow.app.send_keys("RET");
    flow.ran(&[adds]);
    flow.app
        .wait_for("the end", |state| state["modeline"].is_null());
    let sums = "own src/lib.rs --only=sums";
    flow.app.send_keys("M-> C-c c t");
    flow.ran(&[adds, sums]);
    flow.app
        .wait_for("the end", |state| state["modeline"].is_null());

    // What the project's own `compile` says is in the prompt, below what ran before.
    flow.app.send_keys("C-c c c");
    let state = flow.app.wait_for("the person's own command", |state| {
        state["prompts"][0]["completion"]["rows"]
            .to_string()
            .contains("echo compile")
    });
    let rows = state["prompts"][0]["completion"]["rows"]
        .as_array()
        .unwrap();
    let at = rows
        .iter()
        .position(|row| row.to_string().contains("echo compile"));
    assert_eq!(at, Some(2), "{rows:?}");
    flow.app.send_keys("C-n C-n RET");
    flow.ran(&[adds, sums, "compile handed"]);
}
