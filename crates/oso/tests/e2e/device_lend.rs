//! Lending a device to an agent in the running app (ADR 0357, step 7): `a` asks, and only a `y` lends;
//! the header and `*Device log*` say so; each end of a loan ends it, and a restart carries none; and an
//! agent reads none of it. `simctl` and the helper are the stand-ins of `device`.
//!
//! Must not depend on: the app's internals, or what the tests of the loans and of the borrowers check.

use serde_json::json;

use super::agent::{AFTER_TYPING, let_in};
use super::device::{Flow, RED, text};
use super::harness::App;

/// Waits until the header says that the device is lent, or that it is not. A narrow window says `lent`
/// alone, a wide one `device  lent`.
fn header_says(app: &mut App, lent: bool) {
    app.wait_for(if lent { "`lent`" } else { "no `lent`" }, |state| {
        (state["modeline"].as_str()).is_some_and(|header| {
            let says = header.contains("-- lent  ") || header.contains("-- device  lent  ");
            says == lent && (says || header.contains("-- device  "))
        })
    });
}

impl Flow {
    pub(super) fn header_says(&mut self, lent: bool) {
        header_says(&mut self.app, lent);
    }

    pub(super) fn echo_says(&mut self, wanted: &str) {
        self.app.wait_for(wanted, |state| {
            (state["echo"].as_str()).is_some_and(|echo| echo.contains(wanted))
        });
    }

    /// `a`, and the question's label.
    pub(super) fn asks(&mut self) -> String {
        self.app.send_keys("a");
        let state = self.app.wait_for("the question", |state| {
            state["prompts"]
                .as_array()
                .is_some_and(|all| all.len() == 1)
        });
        (state["prompts"][0]["prompt"].as_str())
            .unwrap_or_default()
            .to_owned()
    }

    /// Lends it to act on as well.
    pub(super) fn lends_to_act(&mut self) {
        self.asks();
        self.app.send_keys("A");
        self.echo_says("to act on: a ends the loan");
        self.app.wait_for("`lent to act`", |state| {
            (state["modeline"].as_str()).is_some_and(|header| header.contains("lent to act"))
        });
    }

    pub(super) fn lends(&mut self) {
        self.asks();
        self.app.send_keys("y");
        self.echo_says("iPhone 17 is lent to ");
        self.header_says(true);
    }
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_device_is_lent_by_a_y_alone_and_the_person_ends_it() {
    let mut flow = Flow::new("device-lend", Some("red"));
    flow.shows(RED);
    flow.says("iPhone 17 is live.");
    flow.app.send_keys("a");
    flow.echo_says("No agent is connected");
    let mut agent = let_in(&mut flow.app);

    let asked = flow.asks();
    assert!(
        asked.starts_with("Lend iPhone 17 (iOS 26.5) to "),
        "{asked}"
    );
    assert!(
        asked
            .contains("? Until you end it, it sees all the device shows: accounts signed in there"),
        "{asked}"
    );
    assert!(
        asked.contains("oso does not ask before each act"),
        "{asked}"
    );
    flow.app.send_keys("n");
    flow.app
        .wait_for("no question", |state| state["prompts"] == json!([]));
    flow.header_says(false);

    flow.lends();
    // The echo area may name the device, and `C-g` clears it: nothing else does.
    flow.app.send_keys("C-g");
    std::thread::sleep(AFTER_TYPING);
    for what in ["screen", "state"] {
        let said = agent.call(what, None).expect(what).to_string();
        assert!(!said.contains("iPhone"), "{what}: {said}");
    }
    let refused = agent.run("device-lend", None, "change").unwrap_err();
    assert!(refused.contains("needs a person"), "{refused}");
    // Hidden, it stays lent.
    flow.app.send_keys("C-x b * s c r a t c h * RET");
    flow.app.send_keys("C-x b RET");
    flow.says("iPhone 17 is live.");
    flow.header_says(true);

    flow.app.send_keys("a");
    flow.echo_says("The loan of iPhone 17 ended: you ended it");
    flow.header_says(false);
    flow.lends();
    flow.app.run_command("device-lend-end", None).unwrap();
    flow.header_says(false);

    // In half the window the rows are cut.
    flow.app
        .send_keys("C-x 1 C-x b * D e v i c e SPC l o g * RET");
    let state = (flow.app).wait_for("the log", |state| state["buffer"]["name"] == "*Device log*");
    let rows: Vec<&str> = (state["text"]["rows"].as_array().into_iter().flatten())
        .filter_map(|row| row.as_str())
        .collect();
    let log = rows.join("\n");
    assert_eq!(log.matches("  iPhone 17  lent").count(), 2, "{log}");
    assert_eq!(
        log.matches("  iPhone 17  the loan ended: you ended it")
            .count(),
        2,
        "{log}"
    );
    std::thread::sleep(AFTER_TYPING);
    let state = agent.call("state", None).expect("the state").to_string();
    assert!(!state.contains("iPhone"), "{state}");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_loan_ends_with_its_agent_its_device_its_buffer_and_oso() {
    let mut flow = Flow::new("device-lend-ends", Some("red"));
    flow.shows(RED);
    flow.says("iPhone 17 is live.");
    let agent = let_in(&mut flow.app);
    flow.lends();
    drop(agent);
    flow.echo_says("The loan of iPhone 17 ended: its agent left");
    flow.header_says(false);

    flow.app.run_command("agent-channel-stop", None).unwrap();
    let agent = let_in(&mut flow.app);
    flow.lends();
    flow.does("off");
    flow.echo_says("The loan of iPhone 17 ended: the device is off");
    flow.header_says(false);
    flow.app.send_keys("a");
    flow.echo_says("iPhone 17 is not live, so it is not lent");
    drop(agent);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_kill_ends_a_loan() {
    let mut flow = Flow::new("device-lend-killed", Some("red"));
    flow.shows(RED);
    flow.says("iPhone 17 is live.");
    let _agent = let_in(&mut flow.app);
    flow.lends();
    flow.app.send_keys("C-x k RET");
    flow.echo_says("The loan of iPhone 17 ended: its buffer was killed");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_restart_carries_no_loan() {
    let mut flow = Flow::new("device-lend-restarts", Some("red"));
    flow.shows(RED);
    flow.says("iPhone 17 is live.");
    let _agent = let_in(&mut flow.app);
    flow.lends();
    let before = flow.app.instances_beside();
    let _ = flow.app.run_command("oso-restart", None);
    // Dropped before `flow`, whose instance waits then for the end of a log this one holds open.
    let mut new = App::started_by_a_restart_of(&flow.app, &before);
    assert!(flow.app.wait_for_exit().success(), "the oso going exits");
    new.wait_until_ready();
    new.wait_for("the device", |state| {
        text(state).contains("iPhone 17 is live.")
    });
    header_says(&mut new, false);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn with_two_agents_the_person_chooses_and_one_that_left_gets_nothing() {
    let mut flow = Flow::new("device-lend-two", Some("red"));
    flow.shows(RED);
    flow.says("iPhone 17 is live.");
    let first = let_in(&mut flow.app);
    let second = let_in(&mut flow.app);
    flow.app.send_keys("a");
    let state = flow.app.wait_for("the agents", |state| {
        let completion = &state["prompts"][0]["completion"];
        (completion["rows"].as_array()).is_some_and(|rows| rows.len() == 2)
    });
    let label = state["prompts"][0]["prompt"].as_str().unwrap_or_default();
    assert!(label.starts_with("Lend this device to:"), "{label}");
    flow.app.send_keys("RET");
    flow.app.wait_for("the question", |state| {
        (state["prompts"][0]["prompt"].as_str())
            .is_some_and(|label| label.starts_with("Lend iPhone 17"))
    });
    // Whichever it was, neither is there any more at the `y`.
    drop((first, second));
    flow.app.run_command("agent-channel-stop", None).unwrap();
    flow.app.send_keys("y");
    flow.echo_says("Nothing was lent: ");
    flow.header_says(false);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_question_the_window_would_cut_is_not_asked_and_closes_when_it_no_longer_fits() {
    const TOO_NARROW: &str = "The window is too narrow to ask the whole question";
    let mut flow = Flow::new("device-lend-narrow", Some("red"));
    flow.shows(RED);
    flow.says("iPhone 17 is live.");
    let _agent = let_in(&mut flow.app);
    flow.asks();
    // Its keys are oso's, not the question's.
    let larger = ["M-="; 24].join(" ");
    flow.app.send_keys(&larger);
    flow.echo_says(TOO_NARROW);
    let state = flow.app.state();
    assert_eq!(state["prompts"], json!([]));
    flow.app.send_keys("a");
    flow.echo_says(TOO_NARROW);
    flow.header_says(false);
    flow.app.run_command("text-scale-reset", None).unwrap();
    flow.lends();
}
