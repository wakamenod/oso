//! Copy mode (ADR 0203), as the author's ghostel: `C-c C-t` freezes the screen and scrollback
//! into `*terminal* (copy)`, shown in the terminal's place, where search, the region and `M-w`
//! work; the program's output goes on meanwhile and shows once `q` goes back; a typed key goes
//! back and reaches the program; and the agent channel reads the copy only while the person
//! lets it read the terminal. `C-SPC` enters it with the mark set, `C-c M-p` at the prompt
//! before, by OSC 133's marks, and from the floating terminal the copy shows in the float, where
//! isearch, the region and `M-w` work, and the window beneath stays as it was (ADR 0268).
//!
//! Must not depend on: the app's internals, or logic a lower layer can test: the read, the
//! join of soft-wrapped rows and the keys have their own tests.

use std::time::Duration;

use serde_json::{Value, json};

use super::super::agent::let_in;
use super::{open_terminal, rows, start, type_line, wait_for_row};

const COPY: &str = "*terminal* (copy)";

fn name(state: &Value) -> &str {
    state["buffer"]["name"].as_str().unwrap_or_default()
}

/// The rows the selected window shows, as text.
fn shown(state: &Value) -> Vec<String> {
    state["text"]["rows"]
        .as_array()
        .map(|rows| {
            rows.iter()
                .filter_map(|row| row.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// `C-c C-t`, and the copy shown.
fn enter(app: &mut super::App) -> Value {
    app.send_keys("C-c C-t");
    app.wait_for("the copy", |state| name(state) == COPY)
}

/// The terminal shown again.
fn back(app: &mut super::App) -> Value {
    app.wait_for("the terminal again", |state| name(state) == "*terminal*")
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn copy_mode_freezes_the_terminal_copies_and_goes_back() {
    let (_scratch, mut app) = start("terminal-copy");
    open_terminal(&mut app);
    type_line(&mut app, "seq 1 40");
    wait_for_row(&mut app, "40");

    let state = enter(&mut app);
    let modeline = state["modeline"].as_str().unwrap_or_default();
    assert!(modeline.contains("Copy"), "{modeline}");
    assert!(
        shown(&state).iter().any(|row| row == "40"),
        "{:?}",
        shown(&state)
    );
    // Every text command works: a search from the top, the region and `M-w`, which goes back.
    app.send_keys("M-< C-s 2 5 RET C-a C-SPC C-e");
    app.send_keys("M-w");
    let state = back(&mut app);
    assert_eq!(state["kill_ring"]["newest"]["pieces"], json!(["25"]));
    // Nothing of the copy stays.
    let buffers = state["buffers"].to_string();
    assert!(!buffers.contains(COPY), "{buffers}");

    // The program's output goes on while the copy shows, and shows once `q` goes back.
    type_line(&mut app, "sleep 2; echo later");
    enter(&mut app);
    std::thread::sleep(Duration::from_secs(3));
    let state = app.state();
    assert_eq!(name(&state), COPY);
    assert!(
        !shown(&state).iter().any(|row| row == "later"),
        "the copy stays as it was"
    );
    app.send_keys("q");
    back(&mut app);
    wait_for_row(&mut app, "later");

    // A typed key goes back and reaches the program, and the next go there too.
    enter(&mut app);
    app.send_keys("e");
    back(&mut app);
    app.send_keys("c h o SPC t y p e d RET");
    wait_for_row(&mut app, "typed");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_agent_reads_a_copy_only_while_it_may_read_the_terminal() {
    let (_scratch, mut app) = start("terminal-copy-agent");
    open_terminal(&mut app);
    type_line(&mut app, "echo copied-for-the-agent");
    wait_for_row(&mut app, "copied-for-the-agent");
    let mut agent = let_in(&mut app);
    let region = || Some(json!({ "region": true }));
    let select = |app: &mut super::App| {
        app.send_keys("M-< C-s c o p i e d RET C-a C-SPC C-e");
    };

    // Not let read: the copy is withheld too.
    enter(&mut app);
    select(&mut app);
    let refused = agent.call("text", region()).unwrap_err();
    assert!(refused.contains("only the person"), "{refused}");
    app.send_keys("q");
    back(&mut app);

    // Let read: the copy is read.
    app.run_command("terminal-allow-agent-read", None).unwrap();
    enter(&mut app);
    select(&mut app);
    let read = agent.call("text", region()).unwrap();
    assert!(read.to_string().contains("copied-for-the-agent"), "{read}");

    // The leave taken back while the copy shows: the copy follows.
    app.send_keys("C-x 2 C-x o C-x b");
    type_line(&mut app, "*terminal*");
    app.wait_for("the terminal beside the copy", |state| {
        name(state) == "*terminal*"
    });
    app.run_command("terminal-deny-agent-read", None).unwrap();
    app.send_keys("C-x o");
    app.wait_for("the copy selected", |state| name(state) == COPY);
    let refused = agent.call("text", region()).unwrap_err();
    assert!(refused.contains("only the person"), "{refused}");
}

/// Sets the shell's prompt to one that marks itself with OSC 133, as a shell integration's
/// does: `A` before it and `B` after.
fn mark_prompts(app: &mut super::App) {
    type_line(app, r"PS1=$(printf '\033]133;A\007$ \033]133;B\007')");
    type_line(app, "echo marked");
    wait_for_row(app, "marked");
}

fn newest_kill(state: &Value) -> Value {
    state["kill_ring"]["newest"]["pieces"].clone()
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn copy_mode_moves_between_prompts_and_marks_with_c_spc() {
    let (_scratch, mut app) = start("terminal-copy-prompts");
    open_terminal(&mut app);
    mark_prompts(&mut app);
    type_line(&mut app, "echo first");
    wait_for_row(&mut app, "first");
    type_line(&mut app, "echo second");
    wait_for_row(&mut app, "second");

    // `C-c M-p` from the terminal: the copy, at the input of the prompt before the cursor's.
    app.send_keys("C-c M-p");
    app.wait_for("the copy", |state| name(state) == COPY);
    app.send_keys("C-SPC C-e M-w");
    let state = back(&mut app);
    assert_eq!(newest_kill(&state), json!(["echo second"]));

    // In the copy, `C-c M-p` again, `C-c M-n` back, and `C-a` to the input.
    enter(&mut app);
    app.send_keys("C-c M-p C-c M-p C-c M-n C-e C-a C-SPC C-e M-w");
    let state = back(&mut app);
    assert_eq!(newest_kill(&state), json!(["echo second"]));

    // `C-SPC` in the terminal: the copy with the mark at the cursor; `M-<` makes the region.
    app.send_keys("C-SPC");
    app.wait_for("the copy", |state| name(state) == COPY);
    app.send_keys("M-< M-w");
    let state = back(&mut app);
    let kill = newest_kill(&state).to_string();
    assert!(
        kill.contains("echo first") && kill.contains("second"),
        "{kill}"
    );
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_floating_terminal_s_copy_shows_in_the_float_and_it_comes_back() {
    let (_scratch, mut app) = start("terminal-copy-float");
    app.send_keys("C-`");
    app.wait_for("the floating terminal's prompt", |state| {
        state["float"]["shown"] == true && rows(state).iter().any(|row| !row.is_empty())
    });
    type_line(&mut app, "echo in-the-float");
    wait_for_row(&mut app, "in-the-float");
    app.send_keys("C-c C-t");
    let state = app.wait_for("the copy in the float", |state| {
        state["float"]["buffer"] == "*float-terminal* (copy)"
    });
    assert_eq!(state["float"]["shown"], true, "the float stays");
    assert_eq!(
        name(&state),
        "*scratch*",
        "the window beneath is not touched"
    );
    // isearch, the region and `M-w` in the float: the output's line, and back to the terminal.
    app.send_keys("C-r i n - t h e - f l o a t RET C-a C-SPC C-e M-w");
    let state = app.wait_for("the float's terminal again", |state| {
        state["float"]["buffer"] == "*float-terminal*" && state["float"]["shown"] == true
    });
    assert_eq!(newest_kill(&state), json!(["in-the-float"]));
    let buffers = state["buffers"].to_string();
    assert!(!buffers.contains("(copy)"), "{buffers}");
    // `` C-` `` in the copy hides the float and leaves copy mode.
    app.send_keys("C-c C-t");
    app.wait_for("the copy in the float", |state| {
        state["float"]["buffer"] == "*float-terminal* (copy)"
    });
    app.send_keys("C-`");
    let state = app.wait_for("the float hidden", |state| state["float"].is_null());
    let buffers = state["buffers"].to_string();
    assert!(!buffers.contains("(copy)"), "{buffers}");
    assert_eq!(
        name(&state),
        "*scratch*",
        "the window beneath shows what it showed"
    );
}

/// The copy has the terminal's foreground colors (ADR 0203, step 3): the same command, once
/// printing plain text and once red, gives copies drawn alike but for the red, on macOS, which
/// alone draws text so far (ADR 0036).
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_copy_of_colored_output_is_drawn_in_its_colors() {
    let (_scratch, mut app) = start("terminal-copy-colors");
    app.visual_aids_off();
    open_terminal(&mut app);
    let mut copies = Vec::new();
    for text in [r"C='same-line\n'", r"C='\033[31msame-line\033[0m\n'"] {
        type_line(&mut app, text);
        type_line(&mut app, "clear; printf \"$C\"");
        // `clear` takes the command line away too: the line is the screen's first.
        app.wait_for("the line", |state| {
            rows(state).first().is_some_and(|row| row == "same-line")
        });
        let state = enter(&mut app);
        assert_eq!(state["buffer"]["highlighted"], true);
        copies.push(cfg!(target_os = "macos").then(|| app.screenshot()));
        app.send_keys("q");
        back(&mut app);
    }
    if let [Some(plain), Some(red)] = &copies[..] {
        let text = 0..plain.height / 2;
        assert!(red.differs_in(plain, text) > 0, "the red is drawn");
    }
}

/// `C-s` in a terminal: copy mode with `M-s l` opened there; `RET` stays in the copy at the
/// line picked, `C-g` gives the search up and goes back to the terminal (ADR 0203, step 4).
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn c_s_searches_the_terminal_s_lines_in_copy_mode() {
    let (_scratch, mut app) = start("terminal-copy-search");
    open_terminal(&mut app);
    // The command line holds none of the lines it prints, so a search finds each once.
    type_line(&mut app, "printf 'line-%s\\n' one two three");
    wait_for_row(&mut app, "line-three");
    let searching = |state: &Value| {
        name(state) == COPY && state["prompts"][0]["prompt"].as_str() == Some("Go to line:")
    };
    app.send_keys("C-s");
    app.wait_for("the search over the copy", searching);
    app.send_keys("= l i n e - t w o");
    app.wait_for("the line listed", |state| {
        state["prompts"][0]["completion"]["count"].as_u64() == Some(1)
    });
    app.send_keys("RET");
    let state = app.wait_for("the line picked", |state| {
        name(state) == COPY && state["prompts"].as_array().is_some_and(Vec::is_empty)
    });
    assert_eq!(name(&state), COPY, "RET stays in the copy");
    app.send_keys("C-a C-SPC C-e M-w");
    let state = back(&mut app);
    assert_eq!(state["kill_ring"]["newest"]["pieces"], json!(["line-two"]));

    // Given up, the search goes back to the terminal.
    app.send_keys("C-s");
    app.wait_for("the search again", searching);
    app.send_keys("C-g");
    let state = back(&mut app);
    let buffers = state["buffers"].to_string();
    assert!(!buffers.contains(COPY), "{buffers}");
}
