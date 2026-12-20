//! The floating terminal (ADR 0202), as the author's popterm: `` C-` `` starts its shell in a
//! float over the windows and hides it with the program still running, the PTY takes the
//! float's size, `C-M-p` moves it at once with no change of size, showing and hiding send its
//! program nothing, its buffer goes once its shell exits, and it and its place go on over
//! `oso-restart`. `C-~` types a quoted `cd` to the buffer's directory, and ``C-M-` `` shows the
//! same terminal in a window below the frame.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test: its place, its
//! keys and its route have their own tests.

use serde_json::{Value, json};

use super::super::harness::{App, Scratch, sockets};
use super::{CONFIG, rows, shows_row, start, terminal, type_line, wait_for_row};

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
    // The next prompt too: one that came later would change the screen compared below.
    app.wait_for("the echo's row and the next prompt", |state| {
        let rows = rows(state);
        let last = rows.iter().rfind(|row| !row.is_empty());
        shows_row(state, "in-the-float") && last.is_some_and(|row| row.ends_with('$'))
    });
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
    let scratch = Scratch::new("terminal-float-restart");
    let config = scratch.write("config.toml", CONFIG.as_bytes());
    // Its shell starts in a directory oso does not start in.
    let file = scratch.write("work/notes.txt", b"notes\n");
    let mut old = App::start_with_config(Some(&file), scratch.path(), &config);
    old.wait_until_ready();
    show_float(&mut old);
    old.send_keys("C-M-p");
    assert_eq!(terminal(&old.state())["float"], "bottom");
    type_line(&mut old, "cd /");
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
    // It stands where it started, not where oso did (ADR 0141), as a prompt for a path says.
    new.send_keys("C-`");
    new.send_keys("C-M-`");
    assert_eq!(new.state()["buffer"]["name"], NAME);
    new.send_keys("C-x C-f");
    let state = new.wait_for("the prompt", |state| {
        state["prompts"][0]["text"].is_string()
    });
    let work = scratch.path().join("work");
    assert_eq!(
        state["prompts"][0]["text"],
        format!("{}/", work.display()).as_str()
    );
    new.send_keys("C-g");
    new.send_keys("C-M-`");
    // Its shell moved before the restart, so C-~ types the cd even to where it started.
    assert_eq!(new.state()["buffer"]["name"], "notes.txt");
    new.send_keys("C-~");
    assert_eq!(new.state()["float"]["shown"], true);
    type_line(&mut new, "echo \"in:${PWD##*/}\"");
    wait_for_row(&mut new, "in:work");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn c_tilde_cds_to_the_buffer_s_directory_and_c_m_backtick_shows_it_below() {
    let scratch = Scratch::new("terminal-float-cd");
    let config = scratch.write("config.toml", CONFIG.as_bytes());
    // A directory whose name needs quoting: a space and a quote.
    let file = scratch.write("with space/it's/notes.txt", b"notes\n");
    let mut app = App::start_with_config(Some(&file), scratch.path(), &config);
    app.wait_until_ready();
    // The first starts the shell there, so no cd is typed.
    app.send_keys("C-~");
    app.wait_for("the floating terminal's prompt", |state| {
        state["float"]["shown"] == true && terminal(state)["running"] == true
    });
    // The part of the directory under the scratch one, short enough for a row.
    let said = "echo \"in:${PWD#*float-cd}\"";
    type_line(&mut app, said);
    wait_for_row(&mut app, "in:/with space/it's");
    // Moved away, C-~ hides it, and the next types the quoted cd.
    type_line(&mut app, "cd /");
    app.send_keys("C-~");
    assert_eq!(app.state()["float"], Value::Null);
    app.send_keys("C-~");
    assert_eq!(app.state()["float"]["shown"], true);
    type_line(&mut app, "clear");
    type_line(&mut app, said);
    wait_for_row(&mut app, "in:/with space/it's");
    app.send_keys("C-~");
    assert_eq!(app.state()["float"], Value::Null);
    // C-M-` shows the same terminal in a window below, and selects it.
    let before = app.state()["windows"].as_array().map(Vec::len);
    app.send_keys("C-M-`");
    let state = app.state();
    assert_eq!(
        state["windows"].as_array().map(Vec::len),
        before.map(|n| n + 1)
    );
    assert_eq!(state["buffer"]["name"], NAME);
    assert_eq!(state["terminals"].as_array().map(Vec::len), Some(1));
    // Its PTY takes the window's size, fewer rows than the float's.
    app.wait_for("the window's size", |state| {
        terminal(state)["size"]["rows"]
            .as_u64()
            .is_some_and(|rows| rows < 20)
    });
    // C-` hides whichever shows it: the window goes, and the file is selected again.
    app.send_keys("C-`");
    let state = app.state();
    assert_eq!(state["windows"].as_array().map(Vec::len), before);
    assert_eq!(state["buffer"]["name"], "notes.txt");
    assert_eq!(terminal(&state)["running"], true);
    app.send_keys("C-M-`");
    app.send_keys("C-M-`");
    assert_eq!(app.state()["windows"].as_array().map(Vec::len), before);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_input_method_composes_at_the_floating_terminal_s_cursor_and_commits_into_its_program() {
    let (_scratch, mut app) = start("terminal-float-ime");
    app.visual_aids_off();
    let beneath = app.wait_for("the IME on beneath", |state| {
        state["ime"]["allowed"] == true && !state["ime"]["area"].is_null()
    });
    let beneath = beneath["ime"]["area"].clone();
    show_float(&mut app);
    // The candidate window goes to the float's terminal's cursor, not the window beneath's.
    let state = app.wait_for("the IME at the float's cursor", |state| {
        state["ime"]["allowed"] == true && state["ime"]["area"] != beneath
    });
    let area = &state["ime"]["area"];
    let top = area["y"].as_f64().expect("a cursor area");
    let bottom = top + area["height"].as_f64().expect("its height");
    assert!(
        top > beneath["y"].as_f64().expect("the area beneath"),
        "below the window beneath's first row"
    );
    let (top, bottom) = (top as u32, bottom.ceil() as u32);
    let before = app.screenshot();
    app.try_call("ime", Some(json!({ "preedit": "にほ", "range": [6, 6] })))
        .unwrap();
    app.wait_for("the preedit", |state| state["ime"]["preedit"] == "にほ");
    let composing = app.screenshot();
    // The preedit is drawn on the row the candidate window was given.
    let changed = composing.differs_in(&before, top..bottom);
    assert!(changed > 0, "nothing drawn on the cursor's row");
    // Its commits go to the program, and the float stays.
    app.try_call("ime", Some(json!({ "commit": "日本" })))
        .unwrap();
    app.try_call("ime", Some(json!({ "commit": "語" })))
        .unwrap();
    let state = app.state();
    assert_eq!(state["float"]["shown"], true, "the text kept it");
    app.send_keys("RET");
    wait_for_row(&mut app, "日本語");
    assert_eq!(app.state()["float"]["shown"], true);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn what_the_floating_terminal_s_program_prints_unasked_is_drawn() {
    use std::time::Duration;
    let (_scratch, mut app) = start("terminal-float-drawn");
    app.visual_aids_off();
    show_float(&mut app);
    // Printed a while after the keys, so that their own frames are over before it comes. The
    // sum is the shell's, so that the echo of the line typed never reads as it.
    type_line(&mut app, "sleep 2; echo printed-$((20+1))");
    std::thread::sleep(Duration::from_millis(500));
    // Nothing but `take-timings` is asked until it is printed, as no other request draws.
    let frames = |app: &mut App| app.call("take-timings", None)["frames"].as_u64();
    let before = frames(&mut app).expect("a count of frames");
    std::thread::sleep(Duration::from_secs(4));
    let after = frames(&mut app).expect("a count of frames");
    assert!(after > before, "no frame drew what the program printed");
    let state = wait_for_row(&mut app, "printed-21");
    assert_eq!(state["float"]["shown"], true);
}

/// A left press and release at `at`, a frame cell.
fn click_at(app: &mut App, at: &Value) {
    app.call("mouse", Some(json!({ "press": "left", "at": at })));
    app.call("mouse", Some(json!({ "release": "left", "at": at })));
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_click_or_a_drag_in_the_floating_terminal_keeps_it_and_one_outside_hides_it() {
    let (_scratch, mut app) = start("terminal-float-mouse");
    app.visual_aids_off();
    let state = show_float(&mut app);
    let area = &state["windows"][0]["area"];
    let place = |key: &str| area[key].as_u64().expect("an area's place");
    let size = |key: &str| area[key].as_u64().expect("an area's size");
    let middle = json!({
        "row": place("row") + size("rows") / 2,
        "column": place("column") + size("columns") / 2,
    });
    click_at(&mut app, &middle);
    assert_eq!(
        app.state()["float"]["shown"],
        true,
        "a click in it keeps it"
    );

    // A drag selects its cells, and its release enters copy mode in the float (ADR 0268),
    // which `M-w` leaves for the terminal again, in the float still.
    let right = json!({ "row": middle["row"], "column": middle["column"].as_u64().unwrap() + 4 });
    app.call("mouse", Some(json!({ "press": "left", "at": middle })));
    app.call("mouse", Some(json!({ "move": true, "at": right })));
    app.call("mouse", Some(json!({ "release": "left", "at": right })));
    app.wait_for("the drag's copy in the float", |state| {
        state["float"]["buffer"] == "*float-terminal* (copy)" && state["float"]["shown"] == true
    });
    app.send_keys("M-w");
    app.wait_for("the floating terminal again", |state| {
        state["float"] == json!({ "buffer": NAME, "shown": true })
    });

    // Keys still go to its program.
    type_line(&mut app, "echo after-the-mouse");
    wait_for_row(&mut app, "after-the-mouse");

    let corner = json!({ "row": place("row"), "column": place("column") });
    click_at(&mut app, &corner);
    assert_eq!(
        app.state()["float"],
        Value::Null,
        "a press outside hides it"
    );
}
