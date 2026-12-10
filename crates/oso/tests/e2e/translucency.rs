//! The background while the window is unfocused (ADR 0257): translucent at
//! `[ui] unfocused_translucency` while unfocused, opaque again on focus, a new strength applied
//! at once while unfocused, and the dev screenshot opaque and unchanged throughout, a terminal
//! and the divider beside it too. Focus comes through the dev socket's `focus`, as a real focus
//! change would.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. The setting's
//! range is in the tests of config, the clear's pixels in the renderer's pixel tests.

use serde_json::json;

use super::config::{replace, with_config};
use super::harness::App;

/// A table this oso does not know, so that a look at the file says something.
const SAID: &str = "[later]\n";
/// What it says.
const SAID_ECHO: &str = "Configuration: 1 problem, see *Messages*";

/// Plays a focus change in the instance.
fn focus(app: &mut App, focused: bool) {
    let reply = app.call("focus", Some(json!({ "focused": focused })));
    assert_eq!(reply["focused"], focused, "{reply}");
}

/// Waits until the presented frames' background is at `alpha`.
fn wait_for_alpha(app: &mut App, alpha: f64, what: &str) {
    app.wait_for(what, |state| {
        state["background_alpha"]
            .as_f64()
            .is_some_and(|got| (got - alpha).abs() < 1e-3)
    });
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_background_is_translucent_only_while_unfocused_and_screenshots_stay_opaque() {
    let (scratch, config) = with_config("translucency", b"[ui]\nunfocused_translucency = 0.5\n");
    let mut app = App::start_with_config(None, scratch.path(), &config);
    app.wait_until_ready();
    focus(&mut app, true);
    wait_for_alpha(&mut app, 1.0, "opaque while focused");
    let focused = app.screenshot();

    focus(&mut app, false);
    wait_for_alpha(
        &mut app,
        0.5,
        "translucent while unfocused, at the file's strength",
    );
    let unfocused = app.screenshot();
    assert!(
        unfocused.rgba.chunks_exact(4).all(|pixel| pixel[3] == 255),
        "a screenshot is opaque"
    );
    assert!(
        unfocused.rgba == focused.rgba,
        "a screenshot is the same focused or not"
    );

    focus(&mut app, true);
    wait_for_alpha(&mut app, 1.0, "opaque again on focus");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_strength_of_zero_keeps_the_background_opaque() {
    let text = format!("[ui]\nunfocused_translucency = 0\n{SAID}");
    let (scratch, config) = with_config("translucency-off", text.as_bytes());
    let mut app = App::start_with_config(None, scratch.path(), &config);
    app.wait_until_ready();
    app.wait_for("the look", |state| state["echo"] == SAID_ECHO);
    focus(&mut app, false);
    let state = app.state();
    assert_eq!(state["background_alpha"], 1.0, "off");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_new_strength_applies_at_once_while_unfocused() {
    let (scratch, config) = with_config(
        "translucency-reload",
        b"[ui]\nunfocused_translucency = 0.5\n",
    );
    let mut app = App::start_with_config(None, scratch.path(), &config);
    app.wait_until_ready();
    focus(&mut app, false);
    wait_for_alpha(&mut app, 0.5, "translucent while unfocused");

    replace(&config, "[ui]\nunfocused_translucency = 0.2\n");
    wait_for_alpha(&mut app, 0.8, "the new strength, while still unfocused");
    replace(&config, "[ui]\nunfocused_translucency = 0\n");
    wait_for_alpha(&mut app, 1.0, "off, while still unfocused");
    replace(&config, "[ui]\n");
    wait_for_alpha(&mut app, 0.6, "the default, while still unfocused");

    focus(&mut app, true);
    wait_for_alpha(&mut app, 1.0, "opaque again on focus");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_terminal_beside_a_window_keeps_screenshots_opaque_and_unchanged() {
    // `/bin/sh`, not a login shell, so that no startup file of the person's runs; the default
    // strength.
    let text = b"[terminal]\nshell = \"/bin/sh\"\nlogin = false\n";
    let (scratch, config) = with_config("translucency-terminal", text);
    let mut app = App::start_with_config(None, scratch.path(), &config);
    app.wait_until_ready();
    app.visual_aids_off();
    app.send_keys("C-x 3 C-x o");
    app.run_command("terminal", None).expect("terminal runs");
    app.wait_for("the shell's prompt", |state| {
        let terminal = &state["terminals"][0];
        let rows = terminal["rows"].as_array();
        terminal["running"] == true
            && rows.is_some_and(|rows| rows.iter().any(|row| row.as_str() != Some("")))
    });
    focus(&mut app, true);
    wait_for_alpha(&mut app, 1.0, "opaque while focused");
    let focused = app.screenshot();

    focus(&mut app, false);
    wait_for_alpha(&mut app, 0.6, "translucent at the default strength");
    let unfocused = app.screenshot();
    assert!(
        unfocused.rgba.chunks_exact(4).all(|pixel| pixel[3] == 255),
        "a screenshot is opaque, the terminal and the divider too"
    );
    assert!(
        unfocused.rgba == focused.rgba,
        "a screenshot is the same focused or not"
    );
    focus(&mut app, true);
    wait_for_alpha(&mut app, 1.0, "opaque again on focus");
}
