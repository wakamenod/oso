//! The agent channel's screen as text in the running app (ADR 0294): a file the agent may read
//! gives its rows as drawn, wrapped with the mark, and its modeline; a terminal the person has
//! not let agents read and a buffer only the person reads are their kinds alone; and a prompt
//! the person opened holds every window's rows and never shows what they typed. The dev
//! socket's keys stand in for the person's.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. What each kind of
//! window gives, the holds and the modeline's segments have their own unit tests.

use super::agent::let_in;
use super::config::with_config;
use super::harness::App;

/// The screen's text, as the channel gives it.
fn screen(agent: &mut super::agent::Agent) -> String {
    let reply = agent.call("screen", None).expect("screen");
    assert_eq!(reply["truncated"], false, "{reply}");
    reply["text"].as_str().expect("the text").to_owned()
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_screen_gives_what_the_agent_may_read_as_drawn_and_waits_for_the_persons_prompt() {
    // `/bin/sh`, not a login shell, so that no startup file of the person's runs.
    let text = b"[terminal]\nshell = \"/bin/sh\"\nlogin = false\n";
    let (scratch, config) = with_config("agent-screen", text);
    let long = "word ".repeat(80);
    let notes = scratch.write("notes.txt", format!("alpha beta\n{long}\n").as_bytes());
    // A list of the person's that agents never read, by its name (ADR 0206).
    let theirs = scratch.write("browser/agent-sites", b"example.com\n");
    let mut app = App::start_with_config(Some(&notes), scratch.path(), &config);
    app.wait_until_ready();

    // Three windows: the file at the left, wrapped; the person's list at the top right; a
    // terminal at the bottom right. A split selects the new window.
    app.send_keys("C-x 3");
    app.open_file(&theirs);
    app.wait_for("the person's list", |state| {
        state["buffer"]["name"] == "agent-sites"
    });
    app.send_keys("C-x 2");
    app.run_command("terminal", None).expect("terminal runs");
    app.wait_for("the shell's prompt", |state| {
        let terminal = &state["terminals"][0];
        let rows = terminal["rows"].as_array();
        terminal["running"] == true
            && rows.is_some_and(|rows| rows.iter().any(|row| row.as_str() != Some("")))
    });
    app.send_keys("C-x o");
    app.wait_for("the file selected", |state| {
        state["buffer"]["name"] == "notes.txt"
    });
    app.run_command("toggle-truncate-lines", None)
        .expect("wrapping turns on");

    let mut agent = let_in(&mut app);
    let shown = screen(&mut agent);
    // The file: its rows as drawn, its long line wrapped with the mark, its modeline.
    assert!(shown.contains("\"notes.txt\" (file, "), "{shown}");
    assert!(shown.contains("│alpha beta\n"), "{shown}");
    assert!(
        shown
            .lines()
            .any(|line| line.contains("│word") && line.ends_with('↩')),
        "{shown}"
    );
    assert!(shown.contains("  modeline: "), "{shown}");
    // The person's list and the terminal: their kinds alone.
    assert!(shown.contains("  withheld: the person's only\n"), "{shown}");
    assert!(shown.contains("  withheld: terminal\n"), "{shown}");
    for left_out in ["agent-sites", "example.com"] {
        assert!(!shown.contains(left_out), "{left_out}: {shown}");
    }
    assert_eq!(shown.matches("\nwindow ").count(), 3, "{shown}");

    // A prompt the person opened holds every window's rows: its typed text shows in them.
    app.send_keys("C-x C-f");
    app.wait_for("the prompt", |state| {
        state["prompts"].as_array().is_some_and(|p| !p.is_empty())
    });
    app.send_keys("z q x j");
    let held = screen(&mut agent);
    assert!(
        held.contains("windows' rows withheld: the person is answering a prompt"),
        "{held}"
    );
    assert!(held.contains(", by the person"), "{held}");
    for left_out in ["zqxj", "alpha beta", "modeline", "Find file"] {
        assert!(!held.contains(left_out), "{left_out}: {held}");
    }
    app.send_keys("C-g");
}
