//! Elsewhere than on macOS no program is debugged in a terminal yet (ADR 0371): oso says so before it asks for a build.
//!
//! Must not depend on: the app's internals.

use super::*;

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_terminal_is_refused_before_any_build() {
    let flow = Flow::new("debug-terminal-none");
    let mut app = flow.start();
    app.send_keys("M-< C-c b D");
    prompt(&mut app, "Debug in a terminal in");
    app.send_keys(&format!("{} RET", typing("prog")));
    app.wait_for("the refusal", |state| {
        (state["echo"].as_str()).is_some_and(|said| said.contains("on macOS only so far"))
    });
    assert!(app.state()["prompts"].as_array().is_none_or(Vec::is_empty));
}
