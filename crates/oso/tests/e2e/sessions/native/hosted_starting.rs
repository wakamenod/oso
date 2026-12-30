//! The keys of a native session that is still starting: its composer, hidden, comes back by `a` and `i`
//! (ADR 0308, "Called and put away, as amended"), and no key says that the buffer holds no session.
//!
//! Must not depend on: the app's internals; this drives a real instance over its socket, run from a copy
//! whose host says nothing meanwhile.

use serde_json::Value;

use super::super::super::spaces::trust_restricted;
use super::super::super::worktrees::keys;
use super::hosted_replaced::Copied;
use super::modes::modeline;
use super::{in_composer, text};

/// The conversation's keys, but `a` and `i`: what they ask of its session, and `M->`, its end.
const OTHERS: [&str; 14] = [
    "TAB", "RET", "w", "n", "]", "e", "d", "+", "C-c C-k", "C-c C-q", "C-c C-s", "C-c C-t",
    "S-TAB", "M->",
];

fn starts(state: &Value) -> bool {
    state["composer"]["doing"] == "starting…"
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_session_that_starts_gives_its_hidden_composer_back() {
    let copied = Copied::new("hosted-starting");
    let flow = &copied.hosted.flow;
    let mut app = copied.start();
    app.open_file(&flow.project.join("notes.md"));
    trust_restricted(&mut app, "proj");
    app.wait_for("the project trusted", |state| {
        !modeline(state).contains("restricted")
    });
    copied.with_a_silent_host(|| {
        app.run_command("claude", None).unwrap();
        app.wait_for("the composer of a session that starts", |state| {
            in_composer(state) && starts(state)
        });
        app.send_keys(&keys("kept"));
        for back in ["a", "i"] {
            app.send_keys("C-g");
            app.wait_for("the transcript", |state| !in_composer(state));
            app.send_keys(back);
            let state = app.wait_for("the composer again", in_composer);
            assert_eq!(text(&state), "kept", "{back}: {state}");
            // To the draft's end, and from there to the conversation's: point stays here.
            app.send_keys("M-> M->");
            assert!(in_composer(&app.state()), "M-> after {back}");
        }
        app.send_keys("C-g");
        app.wait_for("the transcript", |state| !in_composer(state));
        for key in OTHERS {
            app.send_keys(key);
            let state = app.state();
            let echo = state["echo"].as_str().unwrap_or_default();
            assert!(!echo.contains("no native session"), "{key}: {echo}");
            assert!(!in_composer(&state), "{key}: {state}");
        }
        assert!(starts(&app.state()), "it started meanwhile");
        app.send_keys("a");
        app.wait_for("the composer at last", in_composer);
    });
    // What was written meanwhile is there once it runs.
    let state = app.wait_for("the session started", |state| !starts(state));
    assert!(in_composer(&state), "{state}");
    assert_eq!(text(&state), "kept", "{state}");
    let _ = app.exchange("exit", None);
}
