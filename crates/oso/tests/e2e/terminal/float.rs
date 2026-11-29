//! The floating terminal (ADR 0202), as the author's popterm: `` C-` `` starts its shell in a
//! float over the windows and hides it with the program still running, the PTY takes the
//! float's size, `C-M-p` moves it at once with no change of size, showing and hiding send its
//! program nothing, its buffer goes once its shell exits, and it and its place go on over
//! `oso-restart`.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test: its place, its
//! keys and its route have their own tests.

use serde_json::{Value, json};

use super::super::harness::{App, sockets};
use super::{rows, shows_row, start, terminal, type_line, wait_for_row};

const NAME: &str = "*float-terminal*";

/// Shows the floating terminal with `` C-` `` and waits for its shell's prompt.
fn show_float(app: &mut App) -> Value {
    app.send_keys("C-`");
    app.wait_for("the floating terminal's prompt", |state| {
        state["float"]["shown"] == true
            && terminal(state)["running"] == true
            && rows(state).iter().any(|row| !row.is_empty())
    })
}

fn size(state: &Value) -> Value {
    terminal(state)["size"].clone()
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_floating_terminal_shows_hides_moves_and_its_buffer_goes_when_its_shell_exits() {
    let (_scratch, mut app) = start("terminal-float");
    app.visual_aids_off();
    let beneath = app.state()["buffer"]["name"].clone();
    let before = app.screenshot();
    let state = show_float(&mut app);
    assert_eq!(state["float"], json!({ "buffer": NAME, "shown": true }));
    assert_eq!(terminal(&state)["name"], NAME);
    assert_eq!(terminal(&state)["float"], "center");
    // The state speaks of the window beneath, as with any float.
    assert_eq!(state["buffer"]["name"], beneath);
    let shown = app.screenshot();
    assert!(
        shown.differs_in(&before, 0..shown.height) > 0,
        "it is drawn"
    );
    // Keys go to its program.
    type_line(&mut app, "echo in-the-float");
    wait_for_row(&mut app, "in-the-float");
    // The PTY takes the float's size, which each place keeps.
    let sized = app.wait_for("the float's size", |state| !size(state).is_null());
    let float_size = size(&sized);
    // Showing and hiding send the program nothing, so its screen stays as it was: no key
    // such as `down` that a shell would answer, and no resize.
    let screen = rows(&app.state());
    for _ in 0..3 {
        app.send_keys("C-`");
        assert_eq!(app.state()["float"], Value::Null);
        app.send_keys("C-`");
        assert_eq!(app.state()["float"]["shown"], true);
    }
    let state = app.state();
    assert_eq!(rows(&state), screen, "nothing reached the shell");
    assert_eq!(size(&state), float_size);
    // Hidden, it keeps running, and the window beneath has the keys again.
    app.send_keys("C-`");
    let state = app.state();
    assert_eq!(state["float"], Value::Null);
    assert_eq!(terminal(&state)["running"], true);
    assert_eq!(state["buffer"]["name"], beneath);
    // C-M-p moves it at once, keeping its size.
    show_float(&mut app);
    for at in ["bottom", "top", "center"] {
        app.send_keys("C-M-p");
        let state = app.state();
        assert_eq!(terminal(&state)["float"], at);
        assert_eq!(state["float"]["shown"], true, "{at}: still shows");
        assert_eq!(size(&state), float_size, "{at}: the same size");
    }
    assert_eq!(app.state()["terminals"].as_array().map(Vec::len), Some(1));
    // Another key of oso's hides it and acts beneath.
    app.send_keys("C-x b");
    let state = app.state();
    assert_eq!(state["float"], Value::Null);
    assert!(state["prompts"].as_array().is_some_and(|p| !p.is_empty()));
    app.send_keys("C-g");
    // Its shell's exit takes its buffer, and the echo area says how it ended.
    show_float(&mut app);
    type_line(&mut app, "exit 3");
    let state = app.wait_for("the floating terminal gone", |state| {
        state["float"].is_null() && state["terminals"].as_array().is_some_and(Vec::is_empty)
    });
    assert_eq!(state["echo"], format!("{NAME} exited 3"));
    // And the next C-` starts another.
    show_float(&mut app);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_floating_terminal_and_its_place_go_on_over_oso_restart() {
    let (_scratch, mut old) = start("terminal-float-restart");
    show_float(&mut old);
    old.send_keys("C-M-p");
    assert_eq!(terminal(&old.state())["float"], "bottom");
    type_line(&mut old, "echo before-restart");
    wait_for_row(&mut old, "before-restart");
    let before = sockets();
    old.run_command("oso-restart", None)
        .expect("oso-restart runs");
    let mut new = App::started_by_a_restart(&before);
    assert!(old.wait_for_exit().success(), "the instance going exits");
    new.wait_until_ready();
    // The float closed with the restart; its terminal and its place are carried.
    let state = new.wait_for("the carried terminal", |state| {
        shows_row(state, "before-restart")
    });
    assert_eq!(state["float"], Value::Null);
    assert_eq!(terminal(&state)["name"], NAME);
    assert_eq!(terminal(&state)["float"], "bottom");
    // C-` shows the same shell again, at the bottom.
    let state = show_float(&mut new);
    assert_eq!(state["terminals"].as_array().map(Vec::len), Some(1));
    assert!(shows_row(&state, "before-restart"));
    type_line(&mut new, "echo after-restart");
    wait_for_row(&mut new, "after-restart");
}
