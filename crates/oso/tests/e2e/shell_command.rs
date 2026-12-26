//! Shell commands in the running app (ADR 0261): `M-!` from a dired listing runs in the
//! directory it lists, which is listed again as the command ends, and `C-g` stops a command
//! that never ends while oso keeps taking keys. `oso-restart` ends an `M-&` once the person says
//! yes, and not before the new instance holds everything.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. The thread, the
//! decoding and the messages have their own tests.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::harness::{App, Scratch};
use super::typing;

/// The shown buffer's rows, whole.
fn rows(app: &mut App) -> Vec<String> {
    let text = app.call("get-text", Some(json!({ "start_row": 0, "rows": 1000 })));
    text["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

/// Waits for a row of the shown buffer to end with `name`.
fn shows_row(app: &mut App, name: &str) {
    let started = Instant::now();
    while !rows(app).iter().any(|row| row.ends_with(name)) {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "no {name} in {:?}",
            rows(app)
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn m_bang_in_a_listing_runs_there_and_lists_it_again() {
    let scratch = Scratch::new("shell-command-listing");
    let notes = scratch.write("listed/notes.md", b"agenda\n");
    let mut app = App::start(Some(&notes), scratch.path());
    app.wait_until_ready();
    app.send_keys("C-x C-j");
    app.wait_for("the listing", |state| state["buffer"]["name"] == "listed/");
    shows_row(&mut app, "notes.md");

    // `:>made.txt` makes an empty file where it runs, with no space to type.
    app.send_keys("M-!");
    app.wait_for("the prompt", |state| {
        state["prompts"]
            .as_array()
            .is_some_and(|all| !all.is_empty())
    });
    app.send_keys(&typing(":>made.txt"));
    app.send_keys("RET");
    // The listing is listed again as the command ends, not at its watch's next look.
    shows_row(&mut app, "made.txt");
    assert!(scratch.path().join("listed/made.txt").is_file());
    let state = app.wait_for("the end said", |state| {
        state["echo"] == "(Shell command succeeded with no output)"
    });
    assert_eq!(state["buffer"]["name"], "listed/", "{state}");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn c_g_stops_a_shell_command_that_never_ends() {
    let scratch = Scratch::new("shell-command-stop");
    let notes = scratch.write("notes.md", b"agenda\n");
    let mut app = App::start(Some(&notes), scratch.path());
    app.wait_until_ready();

    app.send_keys("M-!");
    app.wait_for("the prompt", |state| {
        state["prompts"]
            .as_array()
            .is_some_and(|all| !all.is_empty())
    });
    app.send_keys(&typing("sleep"));
    app.send_keys("SPC 1 0 0 0 RET");
    app.wait_for("the seconds counted", |state| {
        state["echo"].as_str().is_some_and(|echo| {
            echo.starts_with("Shell command… ") && echo.ends_with("(C-g stops it)")
        })
    });
    // oso still takes keys meanwhile.
    app.send_keys("C-e");
    app.wait_for("point at the end", |state| state["cursor"]["column"] == 6);
    app.send_keys("C-g");
    app.wait_for("the stop said", |state| {
        state["echo"] == "Shell command stopped"
    });
    // Another can run now.
    app.send_keys("M-!");
    app.wait_for("the prompt", |state| {
        state["prompts"]
            .as_array()
            .is_some_and(|all| !all.is_empty())
    });
    app.send_keys(&typing("true"));
    app.send_keys("RET");
    app.wait_for("the end said", |state| {
        state["echo"] == "(Shell command succeeded with no output)"
    });
}

/// Runs, by `M-&`, a command that writes a byte in `beat` each second as long as it lives.
fn beats(app: &mut App, scratch: &Scratch) -> std::path::PathBuf {
    app.send_keys("M-&");
    app.wait_for("the prompt", |state| {
        state["prompts"]
            .as_array()
            .is_some_and(|all| !all.is_empty())
    });
    let command = "while :;do echo>>beat;sleep 1;done";
    app.send_keys(&typing(command).replace("   ", " SPC "));
    app.send_keys("RET");
    let beat = scratch.path().join("beat");
    let started = Instant::now();
    while size(&beat) < 2 {
        assert!(started.elapsed() < Duration::from_secs(15), "it runs");
        std::thread::sleep(Duration::from_millis(50));
    }
    beat
}

fn size(beat: &std::path::Path) -> u64 {
    std::fs::metadata(beat).map_or(0, |file| file.len())
}

/// Whether the command that writes in `beat` still lives, looked at for 3 s.
fn goes_on(beat: &std::path::Path) -> bool {
    let was = size(beat);
    std::thread::sleep(Duration::from_secs(3));
    size(beat) > was
}

/// Asks for a restart, and answers its question, which names the command, with `answer`.
fn restart(app: &mut App, answer: &str) {
    app.send_keys(&format!("M-x {} RET", typing("oso-restart")));
    app.wait_for("the question", |state| {
        state["prompts"][0]["prompt"]
            == "a shell command runs in *Async Shell Command*; restart anyway? (y or n)"
    });
    app.send_keys(answer);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_restart_ends_an_async_command_once_the_person_says_yes() {
    let scratch = Scratch::new("shell-command-restart");
    let notes = scratch.write("notes.md", b"agenda\n");
    let mut old = App::start(Some(&notes), scratch.path());
    old.wait_until_ready();
    let beat = beats(&mut old, &scratch);
    restart(&mut old, "n");
    assert!(goes_on(&beat), "`n` ends nothing");

    let before = old.instances_beside();
    restart(&mut old, "y");
    let mut new = App::started_by_a_restart_of(&old, &before);
    assert!(old.wait_for_exit().success(), "the instance going exits");
    new.wait_until_ready();
    assert!(!goes_on(&beat), "it ended with its oso");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_restart_that_fails_after_the_yes_has_ended_no_command() {
    let scratch = Scratch::new("shell-command-restart-fails");
    let notes = scratch.write("notes.md", b"agenda\n");
    let config = scratch.write("config.toml", b"");
    // The exit is refused at the last moment, once the new instance holds everything.
    let fail = [("OSO_DEV_RESTART_FAIL", std::ffi::OsStr::new("exit"))];
    let mut app = App::start_with_file_config_and_env(&notes, scratch.path(), &config, &fail);
    app.wait_until_ready();
    let beat = beats(&mut app, &scratch);
    restart(&mut app, "y");
    app.wait_for("the restart given up", |state| {
        (state["echo"].as_str()).is_some_and(|echo| echo.ends_with("everything stays here"))
    });
    assert!(goes_on(&beat), "it runs on");
}
