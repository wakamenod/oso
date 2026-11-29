//! A hosted session's state while the person has scrolled its terminal back (ADR 0121, Q6 as
//! amended), with the attention flow's fake `claude`, which prints the screens a flow writes:
//! the turn's end under a view that stays scrolled back is still read, from the live screen.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test: the live rows'
//! read, the feed and the grid have their own tests.

use serde_json::{Value, json};

use super::attention::{DONE, WORKING, flow, print, sessions, start, state_of};
use super::{ended, terminal};

/// How far the session's terminal is scrolled back, as the dev state says.
fn scrolled(state: &Value) -> u64 {
    terminal(state, "*claude: proj*")
        .and_then(|terminal| terminal["scrolled"].as_u64())
        .unwrap_or(0)
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_turn_that_ends_under_a_scrolled_back_view_is_read_from_the_live_screen() {
    let flow = flow("sessions-scrolled");
    let mut app = start(&flow);
    // Lines enough for a scrollback, then the TUI at work.
    let history: String = (0..300).map(|n| format!("history {n}\n")).collect();
    print(&flow, &format!("{history}{WORKING}"));
    app.wait_for("working", |state| {
        state_of(state, "proj").as_deref() == Some("working")
    });

    // The person scrolls back over the session's output and leaves it so.
    app.call("wheel", Some(json!({ "lines": [0.0, 10.0] })));
    app.wait_for("scrolled back", |state| scrolled(state) > 0);

    // The turn ends: its screen changes under the view, which stays where it is. The state
    // follows the live screen, not the view.
    print(&flow, DONE);
    let state = app.wait_for("done while scrolled back", |state| {
        state_of(state, "proj").as_deref() == Some("done") && scrolled(state) > 0
    });
    let list = sessions(&state)["list"].as_str().unwrap_or_default();
    assert!(!list.contains("may be old"), "{list}");

    // A new turn under the same view is read too.
    print(&flow, WORKING);
    app.wait_for("working again while scrolled back", |state| {
        state_of(state, "proj").as_deref() == Some("working") && scrolled(state) > 0
    });

    flow.exit_with(0);
    app.wait_for("the end", |state| ended(state, "*claude: proj*").is_some());
    super::quit(&mut app);
}
