//! Completion in the running app (ADR 0076): `M-x` lists the commands, narrows as a name is
//! typed, moves with `C-n` and `C-p`, and runs what `RET` takes with the prefix argument
//! given before it; a command that reads opens its prompt after. An `M-x` the socket opened
//! records no history.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. How candidates
//! match and are ordered, and how the float lays them out, have their own tests.

use serde_json::json;

use super::harness::{App, Scratch};
use super::{cursor, numbered_lines, typing};

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn m_x_lists_the_commands_narrows_and_runs_the_one_taken() {
    let scratch = Scratch::new("complete-m-x");
    let file = scratch.write("lines.txt", &numbered_lines(60));
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();

    app.send_keys("M-x");
    let state = app.state();
    let prompt = &state["prompts"][0];
    assert_eq!(prompt["kind"], "complete");
    assert_eq!(prompt["prompt"], "M-x");
    let completion = &prompt["completion"];
    assert_eq!(completion["count"], completion["total"], "all listed");
    assert_eq!(completion["selected"], 0);
    assert_eq!(
        state["ime"]["wanted"], false,
        "off until Japanese is chosen"
    );

    app.send_keys(&format!("{} SPC {}", typing("char"), typing("forward")));
    let completion = app.state()["prompts"][0]["completion"].clone();
    assert_eq!(completion["rows"][0], "forward-char");
    app.send_keys("C-n C-p RET");
    let state = app.state();
    assert_eq!(state["prompts"], json!([]));
    assert_eq!(cursor(&state), (0, 1));

    // The prefix argument goes to the command. What the socket ran is not the person's, so
    // it entered no history and does not come first.
    app.send_keys("C-u 3 M-x");
    let prompt = app.state()["prompts"][0].clone();
    assert_eq!(prompt["prompt"], "3 M-x");
    assert_ne!(prompt["completion"]["rows"][0], "forward-char");
    app.send_keys(&typing("forward-char"));
    app.send_keys("RET");
    assert_eq!(cursor(&app.state()), (0, 4));
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_command_m_x_runs_that_reads_opens_its_prompt_after() {
    let scratch = Scratch::new("complete-goto-line");
    let file = scratch.write("lines.txt", &numbered_lines(60));
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();

    app.send_keys("M-x");
    app.send_keys(&typing("goto-line"));
    app.send_keys("RET");
    let prompts = app.state()["prompts"].clone();
    assert_eq!(prompts[0]["kind"], "number");
    assert_eq!(prompts[0]["prompt"], "Go to line: ");
    assert_eq!(
        prompts.as_array().map(Vec::len),
        Some(1),
        "M-x closed first"
    );
    app.send_keys("1 2 RET");
    assert_eq!(cursor(&app.state()), (11, 0));

    app.send_keys("M-x");
    app.send_keys(&typing("qqqq"));
    app.send_keys("RET");
    let prompt = app.state()["prompts"][0].clone();
    assert_eq!(prompt["message"], "No match", "it stays");
    app.send_keys("C-g");
    assert_eq!(app.state()["prompts"], json!([]));
}

/// What the host hides until its feature is set up is not in `M-x`, and its default keys are
/// unbound, a prefix that binds nothing else too (ADR 0191). No feature hides anything yet, so a
/// dev build hides the stand-ins that `OSO_DEV_HIDDEN_COMMANDS` names.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn m_x_and_the_keys_leave_out_a_hidden_command() {
    let scratch = Scratch::new("complete-hidden");
    let file = scratch.write("lines.txt", &numbered_lines(60));
    let config = scratch.write("config.toml", b"");
    const HIDDEN: [&str; 3] = [
        "mark-whole-buffer",
        "revert-buffer",
        "toggle-truncate-lines",
    ];
    let hidden = HIDDEN.join(",");
    let hidden = std::ffi::OsStr::new(&hidden);
    let set = [("OSO_DEV_HIDDEN_COMMANDS", hidden)];
    let mut app = App::start_with_file_config_and_env(&file, scratch.path(), &config, &set);
    app.wait_until_ready();
    app.wait_for("the stand-ins hidden", |state| {
        let names = state["hidden_commands"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        names.len() == HIDDEN.len() && HIDDEN.iter().all(|name| names.contains(&json!(name)))
    });

    app.send_keys("M-x");
    app.send_keys(&typing("mark-whole-buffer"));
    let completion = app.state()["prompts"][0]["completion"].clone();
    assert_eq!(completion["count"], 0, "{completion}");
    app.send_keys("C-g");
    app.send_keys("M-x");
    app.send_keys(&typing("mark-word"));
    let completion = app.state()["prompts"][0]["completion"].clone();
    assert_eq!(completion["rows"][0], "mark-word", "others stay");
    app.send_keys("C-g");

    app.send_keys("C-x h");
    let state = app.state();
    assert_eq!(state["echo"], "C-x h is undefined");
    // `C-x x g` and `C-x x t` were all `C-x x` bound.
    app.send_keys("C-x x");
    assert_eq!(app.state()["echo"], "C-x x is undefined");
    let refused = app.run_command("mark-whole-buffer", None);
    assert!(refused.is_err(), "{refused:?}");
}
