//! `session-resume` of a session on opencode whose conversation the record does not name, as oso crashed first (ADR
//! 0341, "A resume asks the host again"): what comes of a host that is silent at first; with the fake ACP agent and its
//! plugin in their place.
//!
//! Must not depend on: the app's internals; this drives real instances over their sockets. It signals only
//! hosts proven in the flow's own runtime directory.

use std::fs;
use std::time::Duration;

use serde_json::{Value, json};

use super::super::super::harness::{App, output_of};
use super::super::super::session_hosts::Host;
use super::super::super::worktrees::keys;
use super::hosted::gone_within;
use super::opencode::{CONVERSATION, read};
use super::opencode_hosted::{
    Silent, another, at_work, conversation_recorded, exits, host, opencode, plugged, said,
};
use super::opencode_restart::{never_two, show, shows};
use super::{Flow, in_composer};

/// What is said where neither the record nor a host names the conversation.
const UNKNOWN: &str = "does not resume: oso does not know its conversation";

/// A session at rest, whose oso crashed before the record named its conversation.
fn crashed(test: &str) -> (Flow, Host) {
    let turn = json!([said("m1", "Done."), { "reply": { "stopReason": "end_turn" } }]);
    let (flow, mut old) = at_work(test, &turn);
    shows(&mut old, "Done.");
    fs::remove_file(flow.scratch.path().join("running")).unwrap();
    let host = host(&flow);
    let (record, named) = conversation_recorded(&flow, &mut old);
    old.crash();
    let before = fs::read_to_string(&record).unwrap().replacen(&named, "", 1);
    fs::write(&record, before).unwrap();
    (flow, host)
}

/// [`crashed`], its host does not answer; the next oso, which shows it.
fn unnamed(test: &str) -> (Flow, Silent, App) {
    let (flow, host) = crashed(test);
    let silent = Silent::of(&host);
    let mut new = another(&flow);
    show(&mut new);
    (flow, silent, new)
}

fn echoes(app: &mut App, words: &str) {
    app.wait_for(words, |state| {
        (state["echo"].as_str()).is_some_and(|echo| echo.contains(words))
    });
}

fn resume(app: &mut App) {
    app.run_command("session-resume", None).unwrap();
    echoes(app, "Asking ");
}

/// Silent, its host is said not to answer, and nothing starts. Answering while it is asked, it is attached: the same
/// opencode goes on, and takes the next message.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_resume_asks_a_silent_host_again_and_takes_its_session_over() {
    let (flow, silent, mut new) = unnamed("ocask-late");
    resume(&mut new);
    echoes(&mut new, UNKNOWN);
    never_two(&flow, 1);
    let plugged = plugged(&flow);
    resume(&mut new);
    drop(silent);
    echoes(&mut new, "Reattached proj");
    plugged.again(&mut new);
    new.send_keys("i");
    new.wait_for("the composer", in_composer);
    new.send_keys(&keys("two"));
    new.send_keys("C-c C-c");
    new.wait_for("the second message", |_| {
        read(&flow, "session/prompt").len() == 2
    });
    never_two(&flow, 1);
    assert_eq!(read(&flow, "session/load"), Vec::<Value>::new());
    exits(new);
}

/// `C-g` drops it: its host is left as it was, also once it answers. `a` in the list of hosts attaches it then, which
/// is said, and its row says so.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn c_g_drops_a_resume_that_asks_and_the_list_attaches_the_host() {
    let (flow, silent, mut new) = unnamed("ocask-quit");
    resume(&mut new);
    new.send_keys("C-g");
    echoes(&mut new, "Quit");
    drop(silent);
    let row = |app: &mut App, words: &str| {
        app.wait_for(words, |state| {
            state["buffer"]["name"] == "*Session Hosts*"
                && state["text"]["rows"].to_string().contains(words)
        })
    };
    // Its look comes after the one dropped has ended, as the host answers each in turn.
    new.run_command("session-hosts", None).unwrap();
    row(&mut new, "orphaned");
    new.send_keys("M-< C-n a");
    echoes(&mut new, "Reattached proj");
    // The window is too narrow for the whole of `attached here`.
    let state = row(&mut new, "directory  attached");
    assert_eq!(state["cursor"]["row"], 1, "the cursor stays: {state}");
    never_two(&flow, 1);
    exits(new);
}

/// One that ended while no oso ran: its host's log names the conversation, and it resumes there.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn one_that_ended_while_no_oso_ran_resumes_in_the_conversation_its_host_names() {
    let (flow, _) = crashed("ocask-ended");
    let first = opencode(&flow);
    output_of("kill", &["-TERM", &first.to_string()]).unwrap();
    assert!(
        gone_within(first, Duration::from_secs(30)),
        "{first} runs on"
    );
    let mut new = another(&flow);
    show(&mut new);
    shows(&mut new, "ended while oso was not");
    new.run_command("session-resume", None).unwrap();
    shows(&mut new, "Resumed.");
    new.wait_for("the load", |_| !read(&flow, "session/load").is_empty());
    let loaded = read(&flow, "session/load");
    assert_eq!(loaded[0]["params"]["sessionId"], CONVERSATION);
    assert_eq!(read(&flow, "session/new"), Vec::<Value>::new());
    never_two(&flow, 2);
    exits(new);
}
